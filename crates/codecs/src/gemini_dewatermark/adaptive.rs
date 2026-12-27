use super::{EditCropRect, GeminiWatermarkParams, inpaint::solve_harmonic_sor, resized::star_signed_distance_rect};

/// Applies adaptive Reverse Alpha Blending (`orig = (px - α·logo) / (1 - α)`) inside `roi`,
/// followed by harmonic inpainting on the thin perimeter ring to erase JPEG/resize halos.
/// Returns the optimal solved baseline alpha scale (`k` relative to `0.505`).
pub(super) fn apply_reverse_alpha(
    width: u32,
    height: u32,
    rgba: &mut [u8],
    roi: EditCropRect,
    params: &GeminiWatermarkParams,
) -> f32 {
    let rw = roi.width as usize;
    let rh = roi.height as usize;
    let min_dim = rw.min(rh);
    if min_dim < 6 || roi.x + roi.width > width || roi.y + roi.height > height {
        return 1.0;
    }
    let logo_val = f32::from(params.logo_value.clamp(128, 255));
    let strength_clamped = params.strength.min(200);
    let strength_blend = (f32::from(strength_clamped) / 100.0).min(1.0);
    let strength_boost = if strength_clamped > 100 { f32::from(strength_clamped) / 100.0 } else { 1.0 };
    let alpha_mul = (f32::from(params.alpha_scale_pct.clamp(25, 250)) / 100.0) * strength_boost;
    let passes = params.passes.clamp(1, 3);

    let pad = 8u32;
    let bx0 = roi.x.saturating_sub(pad);
    let by0 = roi.y.saturating_sub(pad);
    let bx1 = (roi.x + roi.width + pad).min(width);
    let by1 = (roi.y + roi.height + pad).min(height);
    let pw = (bx1 - bx0) as usize;
    let ph = (by1 - by0) as usize;
    let ox = (roi.x - bx0) as usize;
    let oy = (roi.y - by0) as usize;
    let signed = build_padded_signed_distance(rw, rh, ox, oy, pw, ph);

    let transparent_bg = has_transparent_roi(width, rgba, roi);
    let mut solved_k = 1.0f32;
    for pass_idx in 0..passes {
        if transparent_bg {
            apply_transparent_reverse_alpha(
                width,
                height,
                rgba,
                roi,
                &signed,
                ox,
                oy,
                bx0,
                by0,
                pw,
                ph,
                alpha_mul,
                logo_val,
                strength_blend,
            );
            continue;
        }
        let mut padded = read_padded_patch(width, rgba, bx0, by0, pw, ph);
        let base_k = solve_optimal_alpha_scale(&padded, &signed, pw, ph, min_dim, logo_val);
        if pass_idx == 0 {
            solved_k = base_k;
        }
        let best_k = base_k * alpha_mul;
        let original = padded.clone();

        apply_interior_reverse_alpha(&mut padded, &signed, best_k, logo_val, min_dim);
        inpaint_perimeter_ring(&mut padded, &signed, min_dim, pw, ph);

        for ly in 1..ph.saturating_sub(1) {
            let gy = by0 as usize + ly;
            for lx in 1..pw.saturating_sub(1) {
                let i = ly * pw + lx;
                if signed[i] < -6.0 {
                    continue;
                }
                let gx = bx0 as usize + lx;
                let idx = (gy * width as usize + gx) * 4;
                for c in 0..3 {
                    let blended = original[i][c] * (1.0 - strength_blend) + padded[i][c] * strength_blend;
                    rgba[idx + c] = blended.round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    solved_k
}

fn has_transparent_roi(width: u32, rgba: &[u8], roi: EditCropRect) -> bool {
    let mut zero = 0usize;
    let mut semi = 0usize;
    let total = (roi.width as usize).saturating_mul(roi.height as usize);
    for y in roi.y..roi.y + roi.height {
        for x in roi.x..roi.x + roi.width {
            let a = rgba[(y as usize * width as usize + x as usize) * 4 + 3];
            if a == 0 {
                zero += 1;
            } else if a < 250 {
                semi += 1;
            }
        }
    }
    zero >= (total / 100).max(8) && semi >= 16
}

#[allow(clippy::too_many_arguments)]
fn apply_transparent_reverse_alpha(
    width: u32,
    height: u32,
    rgba: &mut [u8],
    roi: EditCropRect,
    signed: &[f32],
    ox: usize,
    oy: usize,
    bx0: u32,
    by0: u32,
    pw: usize,
    ph: usize,
    alpha_mul: f32,
    logo_val: f32,
    strength: f32,
) {
    let rw = roi.width as usize;
    let rh = roi.height as usize;
    for ly in 0..ph {
        let gy = by0 as usize + ly;
        if gy >= height as usize {
            continue;
        }
        for lx in 0..pw {
            let gx = bx0 as usize + lx;
            if gx >= width as usize {
                continue;
            }
            let sd = signed[ly * pw + lx];
            if sd <= -0.5 || lx + 2 < ox || ly + 2 < oy || lx >= ox + rw + 2 || ly >= oy + rh + 2 {
                continue;
            }
            let a_w = ((sd + 0.5).clamp(0.0, 1.0) * 0.505 * alpha_mul).clamp(0.0, 0.99);
            if a_w < 0.002 {
                continue;
            }
            let idx = (gy * width as usize + gx) * 4;
            let a_out = f32::from(rgba[idx + 3]) / 255.0;
            if a_out == 0.0 {
                continue;
            }
            let denom = (1.0 - a_w).max(1e-4);
            let a_orig = ((a_out - a_w) / denom).clamp(0.0, 1.0);
            if a_orig <= 0.025 {
                let next_a = (f32::from(rgba[idx + 3]) * (1.0 - strength)).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 3] = next_a;
                if next_a == 0 {
                    rgba[idx..idx + 3].fill(0);
                }
            } else {
                for c in 0..3 {
                    let premul = (f32::from(rgba[idx + c]) * a_out - a_w * logo_val) / (denom * a_orig);
                    let r_val = premul.clamp(0.0, 255.0);
                    let old = f32::from(rgba[idx + c]);
                    rgba[idx + c] = (old + (r_val - old) * strength).round().clamp(0.0, 255.0) as u8;
                }
                let old_a = f32::from(rgba[idx + 3]);
                let new_a = a_orig * 255.0;
                rgba[idx + 3] = (old_a + (new_a - old_a) * strength).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

fn read_padded_patch(width: u32, rgba: &[u8], bx0: u32, by0: u32, pw: usize, ph: usize) -> Vec<[f32; 3]> {
    let mut out = vec![[0.0f32; 3]; pw * ph];
    for ly in 0..ph {
        let gy = by0 as usize + ly;
        for lx in 0..pw {
            let gx = bx0 as usize + lx;
            let idx = (gy * width as usize + gx) * 4;
            out[ly * pw + lx] = [f32::from(rgba[idx]), f32::from(rgba[idx + 1]), f32::from(rgba[idx + 2])];
        }
    }
    out
}

fn build_padded_signed_distance(rw: usize, rh: usize, ox: usize, oy: usize, pw: usize, ph: usize) -> Vec<f32> {
    let half_w = (rw as f32 * 0.5).max(1.0);
    let half_h = (rh as f32 * 0.5).max(1.0);
    let mut signed = vec![-10.0f32; pw * ph];
    for ly in 0..ph {
        for lx in 0..pw {
            signed[ly * pw + lx] =
                star_signed_distance_rect(lx as f32 - ox as f32 + 0.5, ly as f32 - oy as f32 + 0.5, half_w, half_h);
        }
    }
    signed
}

fn apply_interior_reverse_alpha(padded: &mut [[f32; 3]], signed: &[f32], best_k: f32, logo_val: f32, min_dim: usize) {
    let edge_w = if min_dim > 96 { (min_dim as f32 / 56.0).clamp(1.0, 2.6) } else { 1.0 };
    let half_w = edge_w * 0.5;
    for (px, &sd) in padded.iter_mut().zip(signed.iter()) {
        if sd <= -half_w {
            continue;
        }
        let a = ((sd / edge_w + 0.5).clamp(0.0, 1.0) * 0.505 * best_k).clamp(0.0, 0.94);
        if a < 0.008 {
            continue;
        }
        let inv = 1.0 / (1.0 - a);
        for c in px.iter_mut() {
            *c = ((*c - a * logo_val) * inv).clamp(0.0, 255.0);
        }
    }
}

/// Harmonically inpaints the thin anti-aliased perimeter seam (`-ring_out..=ring_in`) bridging
/// the clean exterior and reverse-alpha interior to clear resize/JPEG halos without injecting
/// distant border colors or blurring interior line art.
fn inpaint_perimeter_ring(padded: &mut [[f32; 3]], signed: &[f32], sz: usize, pw: usize, ph: usize) {
    let ring_out = (sz as f32 * 0.038).clamp(1.5, 4.2);
    let ring_in = (sz as f32 * 0.022).clamp(1.0, 2.5);
    let mut ring_mask = vec![0.0f32; pw * ph];
    for ly in 1..ph.saturating_sub(1) {
        for lx in 1..pw.saturating_sub(1) {
            let i = ly * pw + lx;
            let sd = signed[i];
            if sd >= -ring_out && sd <= ring_in {
                ring_mask[i] = 1.0;
            }
        }
    }
    solve_harmonic_sor(padded, &ring_mask, pw, ph, 140);
}

/// Robust median boundary-pair alpha estimator: samples pairs of pixels stepped strictly inside
/// and strictly outside the star boundary along the signed-distance normal, making it immune to
/// upscaled edge blur and crossing high-contrast line art.
fn solve_optimal_alpha_scale(
    padded: &[[f32; 3]],
    signed: &[f32],
    pw: usize,
    ph: usize,
    min_dim: usize,
    logo_val: f32,
) -> f32 {
    let step = (min_dim as f32 * 0.055).clamp(2.5, 6.0);
    let mut estimates = Vec::new();
    for ly in 1..ph.saturating_sub(1) {
        for lx in 1..pw.saturating_sub(1) {
            let sd = signed[ly * pw + lx];
            if sd.abs() > 0.85 {
                continue;
            }
            let gx = signed[ly * pw + (lx + 1)] - signed[ly * pw + (lx - 1)];
            let gy = signed[(ly + 1) * pw + lx] - signed[(ly - 1) * pw + lx];
            let gmag = gx.hypot(gy);
            if gmag < 1e-4 {
                continue;
            }
            let nx = gx / gmag;
            let ny = gy / gmag;
            let ix = (lx as f32 + nx * step).round() as isize;
            let iy = (ly as f32 + ny * step).round() as isize;
            let ox = (lx as f32 - nx * step).round() as isize;
            let oy = (ly as f32 - ny * step).round() as isize;
            if ix < 0
                || iy < 0
                || ox < 0
                || oy < 0
                || ix >= pw as isize
                || iy >= ph as isize
                || ox >= pw as isize
                || oy >= ph as isize
            {
                continue;
            }
            let i_idx = iy as usize * pw + ix as usize;
            let o_idx = oy as usize * pw + ox as usize;
            if signed[i_idx] < 1.5 || signed[o_idx] > -1.5 {
                continue;
            }
            let pin = padded[i_idx];
            let pout = padded[o_idx];
            let l_in = 0.299 * pin[0] + 0.587 * pin[1] + 0.114 * pin[2];
            let l_out = 0.299 * pout[0] + 0.587 * pout[1] + 0.114 * pout[2];
            let denom = logo_val - l_out;
            if denom < 18.0 {
                continue;
            }
            let a = (l_in - l_out) / denom;
            if (0.08..=0.88).contains(&a) {
                estimates.push(a);
            }
        }
    }
    if estimates.len() < 6 {
        return 1.0;
    }
    estimates.sort_by(f32::total_cmp);
    let med_a = estimates[estimates.len() / 2];
    (med_a / 0.505).clamp(0.25, 1.80)
}
