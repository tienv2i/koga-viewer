//! Photon Painter's intensity, gradient and edge reduction detector.
use super::{EditCropRect, GeminiWatermarkParams, compute_gemini_roi};
const BG_48_ALPHA: &[u8; 48 * 48] = include_bytes!("../../assets/gemini/bg_48.alpha");
const BG_96_ALPHA: &[u8; 96 * 96] = include_bytes!("../../assets/gemini/bg_96.alpha");

const ALPHA_THRESHOLD: f32 = 0.002;
const MAX_ALPHA: f32 = 0.99;
/// Banana 3 uses the `48×48` sparkle at ~30% peak opacity vs ~50.6% (`129/255`) in `bg_48.alpha`.
const BANANA3_ALPHA_SCALE: f32 = 0.595;
const DETECT_SCORE_THRESHOLD: f32 = 25.0;
const DETECT_GNCC_THRESHOLD: f32 = 0.25;
const DETECT_EDGE_DROP_THRESHOLD: f32 = 0.15;

struct Template {
    size: u32,
    margin: u32,
    alpha: &'static [u8],
    scale: f32,
}
const PRESETS: [Template; 3] = [
    Template { size: 48, margin: 96, alpha: BG_48_ALPHA, scale: BANANA3_ALPHA_SCALE },
    Template { size: 96, margin: 64, alpha: BG_96_ALPHA, scale: 1.0 },
    Template { size: 48, margin: 32, alpha: BG_48_ALPHA, scale: 1.0 },
];

pub(super) fn remove(width: u32, height: u32, rgba: &mut [u8], params: &GeminiWatermarkParams) -> bool {
    let best = PRESETS
        .iter()
        .filter_map(|t| {
            if params.auto_region && width.min(height) < t.size + t.margin {
                return None;
            }
            let rect = if params.auto_region {
                compute_gemini_roi(
                    width,
                    height,
                    &GeminiWatermarkParams {
                        auto_region: false,
                        size_px: t.size,
                        margin_x: t.margin,
                        margin_y: t.margin,
                        ..*params
                    },
                )
            } else {
                compute_gemini_roi(width, height, params)
            };
            if rect.width != t.size || rect.height != t.size {
                return None;
            }
            evaluate_candidate(rgba, width, rect, t).map(|score| (score, rect, t))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, rect, t)) = best else {
        return false;
    };
    let strength = f32::from(params.strength.min(100)) / 100.;
    for (i, &opacity) in t.alpha.iter().enumerate() {
        let x = rect.x + i as u32 % t.size;
        let y = rect.y + i as u32 / t.size;
        let idx = (y as usize * width as usize + x as usize) * 4;
        let a = f32::from(opacity) / 255. * t.scale;
        for channel in &mut rgba[idx..idx + 3] {
            let restored = reverse_blend_pixel(*channel, a, 255.);
            let old = f32::from(*channel);
            *channel = (old + (f32::from(restored) - old) * strength).round() as u8;
        }
    }
    true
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

fn evaluate_candidate(rgba: &[u8], width: u32, rect: EditCropRect, t: &Template) -> Option<f32> {
    let dim = t.size as usize;
    let count = dim * dim;
    let alpha_u8 = t.alpha;
    let eff_scale = t.scale;
    let logo_val = 255.;
    let mut gray = Vec::with_capacity(count);
    let mut rec_gray = Vec::with_capacity(count);
    let mut alpha_f = Vec::with_capacity(count);

    for ry in 0..dim {
        let y = (rect.y as usize) + ry;
        for rx in 0..dim {
            let x = (rect.x as usize) + rx;
            let idx = (y * (width as usize) + x) * 4;
            let (r, g, b) = (rgba[idx], rgba[idx + 1], rgba[idx + 2]);
            let a = (f32::from(alpha_u8[ry * dim + rx]) / 255.0 * eff_scale).clamp(0.0, MAX_ALPHA);
            gray.push(0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b));
            alpha_f.push(a);
            let rr = reverse_blend_pixel(r, a, logo_val);
            let gg = reverse_blend_pixel(g, a, logo_val);
            let bb = reverse_blend_pixel(b, a, logo_val);
            rec_gray.push(0.299 * f32::from(rr) + 0.587 * f32::from(gg) + 0.114 * f32::from(bb));
        }
    }

    let ncc = pearson_corr(&gray, &alpha_f);
    let (gx, gy) = central_gradients(&gray, dim);
    let (rgx, rgy) = central_gradients(&rec_gray, dim);
    let (agx, agy) = central_gradients(&alpha_f, dim);
    let gncc = 0.5 * (pearson_corr(&gx, &agx) + pearson_corr(&gy, &agy));

    let amag_max = agx.iter().zip(agy.iter()).map(|(&x, &y)| x.hypot(y)).fold(0.0f32, f32::max);
    let edge_thr = amag_max * 0.25;
    let (mut e_before_sum, mut e_after_sum, mut e_n) = (0.0f32, 0.0f32, 0usize);
    for i in 0..gx.len() {
        if agx[i].hypot(agy[i]) > edge_thr {
            e_before_sum += gx[i].hypot(gy[i]);
            e_after_sum += rgx[i].hypot(rgy[i]);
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

    detected.then_some(raw_score)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GeminiCorner, remove_gemini_watermark_rgba};
    #[test]
    fn restores_all_presets_and_preserves_alpha() -> koga_viewer_engine_core::Result<()> {
        let bg = [40u8, 80, 120, 173];
        let original = bg.repeat(240 * 200);
        for t in &PRESETS {
            for corner in [GeminiCorner::BottomRight, GeminiCorner::TopLeft] {
                let mut pixels = original.clone();
                let offset = if corner == GeminiCorner::TopLeft {
                    (t.margin, t.margin)
                } else {
                    (240 - t.margin - t.size, 200 - t.margin - t.size)
                };
                for (i, &alpha) in t.alpha.iter().enumerate() {
                    let a = f32::from(alpha) * t.scale / 255.;
                    let idx = (((offset.1 + i as u32 / t.size) * 240 + offset.0 + i as u32 % t.size) * 4) as usize;
                    for c in &mut pixels[idx..idx + 3] {
                        *c = (f32::from(*c) * (1. - a) + 255. * a).round() as u8;
                    }
                }
                let cleaned = remove_gemini_watermark_rgba(
                    240,
                    200,
                    pixels,
                    &GeminiWatermarkParams { corner, ..Default::default() },
                )?;
                assert!(
                    cleaned.iter().zip(&original).enumerate().all(|(i, (a, b))| a.abs_diff(*b) <= u8::from(i % 4 != 3))
                );
            }
        }
        Ok(())
    }
    #[test]
    fn clean_image_is_unchanged() -> koga_viewer_engine_core::Result<()> {
        let pixels = [100, 110, 120, 255].repeat(200 * 200);
        assert_eq!(remove_gemini_watermark_rgba(200, 200, pixels.clone(), &Default::default())?, pixels);
        Ok(())
    }
}
