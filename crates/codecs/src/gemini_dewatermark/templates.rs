//! Photon Painter's intensity, gradient and edge-drop detector & multi-pass reverse alpha blending.

use super::{
    EditCropRect, GeminiDetectionReport, GeminiSizePreset, GeminiWatermarkParams, compute_corner_roi,
    compute_gemini_roi,
};

const BG_48_ALPHA: &[u8; 48 * 48] = include_bytes!("../../assets/gemini/bg_48.alpha");
const BG_96_ALPHA: &[u8; 96 * 96] = include_bytes!("../../assets/gemini/bg_96.alpha");

const ALPHA_THRESHOLD: f32 = 0.002;
const MAX_ALPHA: f32 = 0.99;
const TRANSPARENT_CLEAR_ALPHA: f32 = 0.025;
const DETECT_SCORE_THRESHOLD: f32 = 25.0;
const DETECT_GNCC_THRESHOLD: f32 = 0.25;
const DETECT_EDGE_DROP_THRESHOLD: f32 = 0.15;

fn roi_has_transparent_bg_watermark(rgba: &[u8], width: u32, rect: EditCropRect, alpha_u8: &[u8]) -> bool {
    let dim = rect.width as usize;
    let total = dim * dim;
    let expected_len = (width as usize).saturating_mul(rect.y as usize + dim).saturating_mul(4);
    if dim == 0 || rgba.len() < expected_len || alpha_u8.len() < total {
        return false;
    }
    let mut zero_alpha = 0usize;
    let mut semi_in_tpl = 0usize;
    for ry in 0..dim {
        let y = rect.y as usize + ry;
        for rx in 0..dim {
            let x = rect.x as usize + rx;
            let a = rgba[(y * width as usize + x) * 4 + 3];
            let ta = alpha_u8[ry * dim + rx];
            if a == 0 {
                zero_alpha += 1;
            } else if a < 250 && ta > 16 {
                semi_in_tpl += 1;
            }
        }
    }
    zero_alpha >= (total / 100).max(8) && semi_in_tpl >= 16
}

fn reverse_blend_rgba_pixel(px: [u8; 4], alpha_w: f32, logo_value: f32) -> [u8; 4] {
    if alpha_w < ALPHA_THRESHOLD {
        return px;
    }
    let a_w = alpha_w.min(MAX_ALPHA);
    let a_out = f32::from(px[3]) / 255.0;
    if a_out == 0.0 {
        return [0, 0, 0, 0];
    }
    let denom = 1.0 - a_w;
    let a_orig = ((a_out - a_w) / denom).clamp(0.0, 1.0);
    if a_orig <= TRANSPARENT_CLEAR_ALPHA {
        return [0, 0, 0, 0];
    }
    let restore = |c: u8| -> u8 {
        let premul = (f32::from(c) * a_out - a_w * logo_value) / (denom * a_orig);
        premul.clamp(0.0, 255.0).round() as u8
    };
    [restore(px[0]), restore(px[1]), restore(px[2]), (a_orig * 255.0).round().clamp(0.0, 255.0) as u8]
}

fn alpha_bytes_for(preset: GeminiSizePreset) -> &'static [u8] {
    match preset {
        GeminiSizePreset::Large => BG_96_ALPHA,
        GeminiSizePreset::Banana3 | GeminiSizePreset::Small | GeminiSizePreset::Auto => BG_48_ALPHA,
    }
}

fn effective_alpha_scale(preset: GeminiSizePreset, params: &GeminiWatermarkParams) -> f32 {
    let user_scale = f32::from(params.alpha_scale_pct.clamp(25, 250)) / 100.0;
    let strength_boost = if params.strength > 100 { f32::from(params.strength.min(200)) / 100.0 } else { 1.0 };
    (preset.default_alpha_scale() * user_scale * strength_boost).clamp(0.05, 3.0)
}

fn candidate_rect(width: u32, height: u32, preset: GeminiSizePreset, params: &GeminiWatermarkParams) -> EditCropRect {
    if params.auto_region {
        let (dim, margin) = preset.metrics();
        compute_corner_roi(width, height, params.corner, dim, margin, margin, (params.offset_x, params.offset_y))
    } else {
        compute_gemini_roi(width, height, params)
    }
}

pub(super) fn detect_and_remove(
    width: u32,
    height: u32,
    rgba: &mut [u8],
    params: &GeminiWatermarkParams,
) -> GeminiDetectionReport {
    let mut report = select_candidate(width, height, rgba, params);
    let (dim, _) = report.resolved_size.metrics();
    if report.rect.width != dim || report.rect.height != dim {
        return report;
    }
    if params.auto_detect && !params.force && !report.detected {
        return report;
    }

    apply_template_passes(width, rgba, report.rect, report.resolved_size, params);
    report.applied = true;
    report
}

fn select_candidate(width: u32, height: u32, rgba: &[u8], params: &GeminiWatermarkParams) -> GeminiDetectionReport {
    if !params.auto_region {
        let rect = compute_gemini_roi(width, height, params);
        let preset = if rect.width == 96 && rect.height == 96 {
            GeminiSizePreset::Large
        } else if rect.width == 48 && rect.height == 48 {
            if params.size_preset == GeminiSizePreset::Banana3 {
                GeminiSizePreset::Banana3
            } else {
                GeminiSizePreset::Small
            }
        } else {
            let resolved = params.size_preset.resolve(width, height);
            return GeminiDetectionReport {
                detected: false,
                applied: false,
                score: 0.0,
                resolved_size: resolved,
                rect,
                template_corr: 0.0,
                diff_corr: 0.0,
                estimated_alpha_scale: resolved.default_alpha_scale(),
            };
        };
        return evaluate_candidate(rgba, width, height, rect, preset, params).1;
    }

    if params.size_preset != GeminiSizePreset::Auto {
        let rect = candidate_rect(width, height, params.size_preset, params);
        return evaluate_candidate(rgba, width, height, rect, params.size_preset, params).1;
    }

    let mut best: Option<(f32, GeminiDetectionReport)> = None;
    for &cand in GeminiSizePreset::ALL_CANDIDATES {
        let (dim, margin) = cand.metrics();
        if width < dim + margin || height < dim + margin {
            continue;
        }
        let rect = candidate_rect(width, height, cand, params);
        let res = evaluate_candidate(rgba, width, height, rect, cand, params);
        if best.as_ref().is_none_or(|b| res.0 > b.0) {
            best = Some(res);
        }
    }
    match best {
        Some((_, rep)) if rep.detected => rep,
        _ => {
            let fallback = params.size_preset.resolve(width, height);
            let rect = candidate_rect(width, height, fallback, params);
            evaluate_candidate(rgba, width, height, rect, fallback, params).1
        }
    }
}

fn apply_template_passes(
    width: u32,
    rgba: &mut [u8],
    rect: EditCropRect,
    preset: GeminiSizePreset,
    params: &GeminiWatermarkParams,
) {
    let dim = rect.width;
    let alpha_u8 = alpha_bytes_for(preset);
    let eff_scale = effective_alpha_scale(preset, params);
    let logo_val = f32::from(params.logo_value.clamp(128, 255));
    let strength = (f32::from(params.strength.min(200)) / 100.0).min(1.0);
    let passes = params.passes.clamp(1, 3);
    let transparent_bg = roi_has_transparent_bg_watermark(rgba, width, rect, alpha_u8);

    for _ in 0..passes {
        for (i, &opacity) in alpha_u8.iter().enumerate() {
            let a = (f32::from(opacity) / 255.0 * eff_scale).clamp(0.0, MAX_ALPHA);
            if a < ALPHA_THRESHOLD {
                continue;
            }
            let x = rect.x + (i as u32 % dim);
            let y = rect.y + (i as u32 / dim);
            let idx = (y as usize * width as usize + x as usize) * 4;
            if transparent_bg {
                let old_px = [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]];
                if old_px[3] == 0 {
                    continue;
                }
                let restored = reverse_blend_rgba_pixel(old_px, a, logo_val);
                if restored[3] == 0 {
                    let next_a = (f32::from(old_px[3]) * (1.0 - strength)).round().clamp(0.0, 255.0) as u8;
                    rgba[idx + 3] = next_a;
                    if next_a == 0 {
                        rgba[idx..idx + 3].fill(0);
                    }
                } else {
                    for c in 0..4 {
                        let old = f32::from(old_px[c]);
                        rgba[idx + c] =
                            (old + (f32::from(restored[c]) - old) * strength).round().clamp(0.0, 255.0) as u8;
                    }
                }
            } else {
                for channel in &mut rgba[idx..idx + 3] {
                    let restored = reverse_blend_pixel(*channel, a, logo_val);
                    let old = f32::from(*channel);
                    *channel = (old + (f32::from(restored) - old) * strength).round() as u8;
                }
            }
        }
    }
}

fn reverse_blend_pixel(channel: u8, alpha: f32, logo_value: f32) -> u8 {
    if alpha < ALPHA_THRESHOLD {
        return channel;
    }
    let a = alpha.min(MAX_ALPHA);
    let orig = (f32::from(channel) - a * logo_value) / (1.0 - a);
    orig.clamp(0.0, 255.0).round() as u8
}

fn pearson_corr(xs: &[f32], ys: &[f32]) -> f32 {
    if xs.len() != ys.len() || xs.is_empty() {
        return 0.0;
    }
    let n = xs.len() as f32;
    let mean_x = xs.iter().sum::<f32>() / n;
    let mean_y = ys.iter().sum::<f32>() / n;
    let (mut cov, mut var_x, mut var_y) = (0.0f32, 0.0f32, 0.0f32);
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - mean_x;
        let dy = y - mean_y;
        cov += dx * dy;
        var_x += dx * dx;
        var_y += dy * dy;
    }
    let denom = (var_x * var_y).sqrt();
    if denom > 1e-6 { (cov / denom).clamp(-1.0, 1.0) } else { 0.0 }
}

fn central_gradients(buf: &[f32], dim: usize) -> (Vec<f32>, Vec<f32>) {
    let inner = dim.saturating_sub(2);
    let mut gx = Vec::with_capacity(inner * inner);
    let mut gy = Vec::with_capacity(inner * inner);
    for y in 1..dim.saturating_sub(1) {
        for x in 1..dim.saturating_sub(1) {
            gx.push(buf[y * dim + (x + 1)] - buf[y * dim + (x - 1)]);
            gy.push(buf[(y + 1) * dim + x] - buf[(y - 1) * dim + x]);
        }
    }
    (gx, gy)
}

fn evaluate_candidate(
    rgba: &[u8],
    width: u32,
    height: u32,
    rect: EditCropRect,
    preset: GeminiSizePreset,
    params: &GeminiWatermarkParams,
) -> (f32, GeminiDetectionReport) {
    let empty = GeminiDetectionReport {
        detected: false,
        applied: false,
        score: 0.0,
        resolved_size: preset,
        rect,
        template_corr: 0.0,
        diff_corr: 0.0,
        estimated_alpha_scale: preset.default_alpha_scale(),
    };
    let (expected_dim, _) = preset.metrics();
    let expected_len = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if rect.width != expected_dim
        || rect.height != expected_dim
        || rect.x + rect.width > width
        || rect.y + rect.height > height
        || rgba.len() < expected_len
    {
        return (-1000.0, empty);
    }

    let dim = expected_dim as usize;
    let count = dim * dim;
    let alpha_u8 = alpha_bytes_for(preset);
    let eff_scale = effective_alpha_scale(preset, params);
    let logo_val = f32::from(params.logo_value.clamp(128, 255));
    let transparent_bg = roi_has_transparent_bg_watermark(rgba, width, rect, alpha_u8);
    let mut gray = Vec::with_capacity(count);
    let mut rec_gray = Vec::with_capacity(count);
    let mut alpha_f = Vec::with_capacity(count);

    for ry in 0..dim {
        let y = (rect.y as usize) + ry;
        for rx in 0..dim {
            let x = (rect.x as usize) + rx;
            let idx = (y * (width as usize) + x) * 4;
            let px = [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]];
            let a = (f32::from(alpha_u8[ry * dim + rx]) / 255.0 * eff_scale).clamp(0.0, MAX_ALPHA);
            alpha_f.push(a);
            if transparent_bg {
                let a_in = f32::from(px[3]) / 255.0;
                gray.push((0.299 * f32::from(px[0]) + 0.587 * f32::from(px[1]) + 0.114 * f32::from(px[2])) * a_in);
                let rec = reverse_blend_rgba_pixel(px, a, logo_val);
                let a_rec = f32::from(rec[3]) / 255.0;
                rec_gray
                    .push((0.299 * f32::from(rec[0]) + 0.587 * f32::from(rec[1]) + 0.114 * f32::from(rec[2])) * a_rec);
            } else {
                gray.push(0.299 * f32::from(px[0]) + 0.587 * f32::from(px[1]) + 0.114 * f32::from(px[2]));
                let rr = reverse_blend_pixel(px[0], a, logo_val);
                let gg = reverse_blend_pixel(px[1], a, logo_val);
                let bb = reverse_blend_pixel(px[2], a, logo_val);
                rec_gray.push(0.299 * f32::from(rr) + 0.587 * f32::from(gg) + 0.114 * f32::from(bb));
            }
        }
    }

    let ncc = pearson_corr(&gray, &alpha_f);
    let (gx, gy) = central_gradients(&gray, dim);
    let (rgx, rgy) = central_gradients(&rec_gray, dim);
    let (agx, agy) = central_gradients(&alpha_f, dim);
    let gncc_raw = 0.5 * (pearson_corr(&gx, &agx) + pearson_corr(&gy, &agy));
    // Also evaluate with clamped gradients so strong background line-art/grout edges cannot swamp
    // subtle low-contrast sparkles (e.g. Banana 3 on bright backgrounds).
    let cgx: Vec<f32> = gx.iter().map(|v| v.clamp(-24.0, 24.0)).collect();
    let cgy: Vec<f32> = gy.iter().map(|v| v.clamp(-24.0, 24.0)).collect();
    let gncc_clamped = 0.5 * (pearson_corr(&cgx, &agx) + pearson_corr(&cgy, &agy));
    let gncc = gncc_raw.max(gncc_clamped);

    let amag_max = agx.iter().zip(agy.iter()).map(|(&x, &y)| x.hypot(y)).fold(0.0f32, f32::max);
    let edge_thr = amag_max * 0.25;
    let (mut e_before_sum, mut e_after_sum, mut e_n) = (0.0f32, 0.0f32, 0usize);
    for i in 0..gx.len() {
        if agx[i].hypot(agy[i]) > edge_thr {
            e_before_sum += gx[i].clamp(-32.0, 32.0).hypot(gy[i].clamp(-32.0, 32.0));
            e_after_sum += rgx[i].clamp(-32.0, 32.0).hypot(rgy[i].clamp(-32.0, 32.0));
            e_n += 1;
        }
    }
    let e_before = if e_n > 0 { e_before_sum / (e_n as f32) } else { 0.0 };
    let e_after = if e_n > 0 { e_after_sum / (e_n as f32) } else { 0.0 };
    let edge_drop = if e_before > 0.5 { ((e_before - e_after) / e_before).clamp(-4.0, 1.0) } else { 0.0 };

    let mut raw_score = (0.35 * ncc.max(0.0) + 0.45 * gncc.max(0.0) + 0.20 * edge_drop.max(0.0)) * 100.0;
    if edge_drop < 0.0 {
        raw_score += edge_drop * 40.0;
    }
    let score = raw_score.clamp(0.0, 100.0);
    let detected =
        score >= DETECT_SCORE_THRESHOLD && gncc >= DETECT_GNCC_THRESHOLD && edge_drop >= DETECT_EDGE_DROP_THRESHOLD;

    (
        raw_score,
        GeminiDetectionReport {
            detected,
            applied: false,
            score,
            resolved_size: preset,
            rect,
            template_corr: ncc,
            diff_corr: gncc,
            estimated_alpha_scale: preset.default_alpha_scale(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GeminiCorner, remove_gemini_watermark_rgba, remove_gemini_watermark_with_report};

    fn stamp_preset(
        pixels: &mut [u8],
        w: u32,
        h: u32,
        preset: GeminiSizePreset,
        corner: GeminiCorner,
        offset: (i32, i32),
    ) {
        let (dim, margin) = preset.metrics();
        let rect = compute_corner_roi(w, h, corner, dim, margin, margin, offset);
        let alpha_u8 = alpha_bytes_for(preset);
        let scale = preset.default_alpha_scale();
        for (i, &alpha) in alpha_u8.iter().enumerate() {
            let a = f32::from(alpha) * scale / 255.0;
            let x = rect.x + (i as u32 % dim);
            let y = rect.y + (i as u32 / dim);
            let idx = ((y * w + x) * 4) as usize;
            for c in &mut pixels[idx..idx + 3] {
                *c = (f32::from(*c) * (1.0 - a) + 255.0 * a).round() as u8;
            }
        }
    }

    #[test]
    fn restores_all_presets_and_preserves_alpha() -> photon_image_viewer_engine_core::Result<()> {
        let bg = [40u8, 80, 120, 173];
        let original = bg.repeat(240 * 200);
        for &preset in GeminiSizePreset::ALL_CANDIDATES {
            for corner in [GeminiCorner::BottomRight, GeminiCorner::TopLeft] {
                let mut pixels = original.clone();
                stamp_preset(&mut pixels, 240, 200, preset, corner, (0, 0));
                let (cleaned, report) = remove_gemini_watermark_with_report(
                    240,
                    200,
                    pixels,
                    &GeminiWatermarkParams { corner, ..Default::default() },
                )?;
                assert!(report.detected && report.applied);
                assert_eq!(report.resolved_size, preset);
                assert!(
                    cleaned.iter().zip(&original).enumerate().all(|(i, (a, b))| a.abs_diff(*b) <= u8::from(i % 4 != 3))
                );
            }
        }
        Ok(())
    }

    #[test]
    fn offset_and_force_options_work_like_photon_painter() -> photon_image_viewer_engine_core::Result<()> {
        let bg = [60u8, 90, 130, 255];
        let original = bg.repeat(256 * 256);
        let mut shifted = original.clone();
        stamp_preset(&mut shifted, 256, 256, GeminiSizePreset::Small, GeminiCorner::BottomRight, (-8, 5));

        let params = GeminiWatermarkParams {
            size_preset: GeminiSizePreset::Small,
            offset_x: -8,
            offset_y: 5,
            ..Default::default()
        };
        let (cleaned, report) = remove_gemini_watermark_with_report(256, 256, shifted, &params)?;
        assert!(report.detected && report.applied);
        assert!(cleaned.iter().zip(&original).all(|(a, b)| a.abs_diff(*b) <= 2));

        // Clean image is untouched unless forced
        let (untouched, rep_clean) =
            remove_gemini_watermark_with_report(256, 256, original.clone(), &GeminiWatermarkParams::default())?;
        assert!(!rep_clean.detected && !rep_clean.applied);
        assert_eq!(untouched, original);

        let forced_params = GeminiWatermarkParams { force: true, ..Default::default() };
        let (forced, rep_forced) = remove_gemini_watermark_with_report(256, 256, original.clone(), &forced_params)?;
        assert!(rep_forced.applied);
        assert_ne!(forced, original);
        Ok(())
    }

    #[test]
    fn clean_image_is_unchanged() -> photon_image_viewer_engine_core::Result<()> {
        let pixels = [100, 110, 120, 255].repeat(200 * 200);
        assert_eq!(remove_gemini_watermark_rgba(200, 200, pixels.clone(), &Default::default())?, pixels);
        Ok(())
    }

    #[test]
    fn removes_porter_duff_sparkle_on_transparent_background_with_opaque_edge()
    -> photon_image_viewer_engine_core::Result<()> {
        let (w, h) = (256u32, 256u32);
        // Transparent background carrying arbitrary non-zero hidden RGB (like real Gemini PNGs).
        let mut original = [125u8, 122, 120, 0].repeat((w * h) as usize);
        // Put an opaque dark shape + semi-transparent edge overlapping the left tip of the Large sparkle.
        let rect = compute_corner_roi(w, h, GeminiCorner::BottomRight, 96, 64, 64, (0, 0));
        for y in 0..h {
            for x in 0..rect.x + 8 {
                let idx = ((y * w + x) * 4) as usize;
                let a = if x < rect.x + 6 { 255 } else { 128 };
                original[idx..idx + 4].copy_from_slice(&[20, 24, 30, a]);
            }
        }
        // Forward Porter-Duff source-over composite of the white 96x96 Gemini sparkle.
        let mut stamped = original.clone();
        for (i, &alpha) in BG_96_ALPHA.iter().enumerate() {
            let aw = f32::from(alpha) / 255.0;
            if aw <= 0.0 {
                continue;
            }
            let x = rect.x + (i as u32 % 96);
            let y = rect.y + (i as u32 / 96);
            let idx = ((y * w + x) * 4) as usize;
            let ab = f32::from(stamped[idx + 3]) / 255.0;
            let ao = aw + ab * (1.0 - aw);
            if ao > 0.0 {
                for c in 0..3 {
                    let premul = aw * 255.0 + (1.0 - aw) * ab * f32::from(stamped[idx + c]);
                    stamped[idx + c] = (premul / ao).round().clamp(0.0, 255.0) as u8;
                }
            }
            stamped[idx + 3] = (ao * 255.0).round().clamp(0.0, 255.0) as u8;
        }

        let (cleaned, report) = remove_gemini_watermark_with_report(w, h, stamped, &GeminiWatermarkParams::default())?;
        assert!(report.detected && report.applied, "expected transparent sparkle to be detected: {report:?}");
        assert_eq!(report.resolved_size, GeminiSizePreset::Large);

        // Transparent pixels inside the sparkle must return to alpha == 0.
        for ry in 0..96u32 {
            for rx in 12..96u32 {
                let idx = (((rect.y + ry) * w + (rect.x + rx)) * 4) as usize;
                assert_eq!(cleaned[idx + 3], 0, "leftover alpha at ({rx},{ry})");
            }
        }
        // Opaque overlapping pixels must recover original dark color and keep alpha == 255.
        let ov_idx = (((rect.y + 48) * w + (rect.x + 3)) * 4) as usize;
        assert_eq!(cleaned[ov_idx + 3], 255);
        assert!(cleaned[ov_idx].abs_diff(20) <= 3);
        // Semi-transparent anti-aliased edge pixel must recover alpha ≈ 128.
        let edge_idx = (((rect.y + 48) * w + (rect.x + 6)) * 4) as usize;
        assert!(cleaned[edge_idx + 3].abs_diff(128) <= 4, "edge alpha={}", cleaned[edge_idx + 3]);
        Ok(())
    }
}
