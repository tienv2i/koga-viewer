use super::{
    EditCropRect, GeminiWatermarkParams,
    inpaint::solve_harmonic_sor,
    resized::{build_gemini_star_alpha, sobel_xy, star_signed_distance},
};

/// Applies adaptive Reverse Alpha Blending (`orig = (px - α·logo) / (1 - α)`) inside `roi`,
/// followed by harmonic inpainting on the thin perimeter ring to erase JPEG/resize halos.
pub(super) fn apply_reverse_alpha(
    width: u32,
    height: u32,
    rgba: &mut [u8],
    roi: EditCropRect,
    params: &GeminiWatermarkParams,
) {
    let sz = roi.width.min(roi.height) as usize;
    if sz < 6 || roi.x + sz as u32 > width || roi.y + sz as u32 > height {
        return;
    }
    let a_base = build_gemini_star_alpha(sz);
    let (tx, ty) = sobel_xy(&a_base, sz, sz);
    let logo_val = f32::from(params.logo_value.clamp(128, 255));
    let alpha_mul = f32::from(params.alpha_scale_pct.clamp(50, 150)) / 100.0;
    let strength = f32::from(params.strength.min(100)) / 100.0;
    let passes = params.passes.clamp(1, 3);

    let pad = 5u32;
    let bx0 = roi.x.saturating_sub(pad);
    let by0 = roi.y.saturating_sub(pad);
    let bx1 = (roi.x + sz as u32 + pad).min(width);
    let by1 = (roi.y + sz as u32 + pad).min(height);
    let pw = (bx1 - bx0) as usize;
    let ph = (by1 - by0) as usize;
    let ox = (roi.x - bx0) as usize;
    let oy = (roi.y - by0) as usize;
    let signed = build_padded_signed_distance(sz, ox, oy, pw, ph);

    let transparent_bg = has_transparent_roi(width, rgba, roi);
    for _ in 0..passes {
        if transparent_bg {
            apply_transparent_reverse_alpha(
                width, height, rgba, roi, &signed, ox, oy, bx0, by0, pw, ph, alpha_mul, logo_val, strength,
            );
            continue;
        }
        let mut patch_rgb = vec![[0.0f32; 3]; sz * sz];
        for y in 0..sz {
            let gy = roi.y as usize + y;
            for x in 0..sz {
                let gx = roi.x as usize + x;
                let idx = (gy * width as usize + gx) * 4;
                patch_rgb[y * sz + x] = [f32::from(rgba[idx]), f32::from(rgba[idx + 1]), f32::from(rgba[idx + 2])];
            }
        }

        let best_k = solve_optimal_alpha_scale(&patch_rgb, &a_base, &tx, &ty, sz, logo_val) * alpha_mul;
        let mut padded = read_padded_patch(width, rgba, bx0, by0, pw, ph);
        let original = padded.clone();

        apply_interior_reverse_alpha(&mut padded, &signed, best_k, logo_val);
        median_denoise_interior(&mut padded, &signed, pw, ph);
        inpaint_perimeter_ring(&mut padded, &original, &signed, sz, pw, ph);

        for ly in 1..ph.saturating_sub(1) {
            let gy = by0 as usize + ly;
            for lx in 1..pw.saturating_sub(1) {
                let i = ly * pw + lx;
                if signed[i] < -4.5 {
                    continue;
                }
                let gx = bx0 as usize + lx;
                let idx = (gy * width as usize + gx) * 4;
                for c in 0..3 {
                    let blended = original[i][c] * (1.0 - strength) + padded[i][c] * strength;
                    rgba[idx + c] = blended.round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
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
    let sz = roi.width.min(roi.height) as usize;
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
            if sd <= -0.5 || lx + 2 < ox || ly + 2 < oy || lx >= ox + sz + 2 || ly >= oy + sz + 2 {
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

fn build_padded_signed_distance(sz: usize, ox: usize, oy: usize, pw: usize, ph: usize) -> Vec<f32> {
    let half = (sz as f32 * 0.5).max(1.0);
    let mut signed = vec![-10.0f32; pw * ph];
    for ly in 0..ph {
        for lx in 0..pw {
            signed[ly * pw + lx] = star_signed_distance(lx as f32 - ox as f32 + 0.5, ly as f32 - oy as f32 + 0.5, half);
        }
    }
    signed
}

fn apply_interior_reverse_alpha(padded: &mut [[f32; 3]], signed: &[f32], best_k: f32, logo_val: f32) {
    for (px, &sd) in padded.iter_mut().zip(signed.iter()) {
        if sd <= 0.0 {
            continue;
        }
        let a = ((sd + 0.5).clamp(0.0, 1.0) * 0.505 * best_k).clamp(0.0, 0.85);
        if a < 0.008 {
            continue;
        }
        let inv = 1.0 / (1.0 - a);
        for c in px.iter_mut() {
            *c = ((*c - a * logo_val) * inv).clamp(0.0, 255.0);
        }
    }
}

/// Applies a 3×3 median filter strictly inside the reverse-alpha interior to damp JPEG chroma noise
/// without blurring sharp structural edges.
fn median_denoise_interior(padded: &mut [[f32; 3]], signed: &[f32], pw: usize, ph: usize) {
    let src = padded.to_vec();
    for ly in 1..ph.saturating_sub(1) {
        for lx in 1..pw.saturating_sub(1) {
            let i = ly * pw + lx;
            if signed[i] <= 2.0 {
                continue;
            }
            for c in 0..3 {
                let mut vals = [
                    src[(ly - 1) * pw + (lx - 1)][c],
                    src[(ly - 1) * pw + lx][c],
                    src[(ly - 1) * pw + (lx + 1)][c],
                    src[ly * pw + (lx - 1)][c],
                    src[i][c],
                    src[ly * pw + (lx + 1)][c],
                    src[(ly + 1) * pw + (lx - 1)][c],
                    src[(ly + 1) * pw + lx][c],
                    src[(ly + 1) * pw + (lx + 1)][c],
                ];
                vals.sort_by(f32::total_cmp);
                padded[i][c] = vals[4];
            }
        }
    }
}

/// Harmonically inpaints the thin perimeter ring (`-ring_out..=ring_in`) bridging the clean exterior
/// and the reverse-alpha interior to eliminate JPEG chroma halos and curve mismatch outlines.
fn inpaint_perimeter_ring(
    padded: &mut [[f32; 3]],
    original: &[[f32; 3]],
    signed: &[f32],
    sz: usize,
    pw: usize,
    ph: usize,
) {
    let ring_out = (sz as f32 * 0.10).clamp(1.5, 4.0);
    let ring_in = (sz as f32 * 0.08).clamp(1.0, 3.0);
    let mut ring_mask = vec![0.0f32; pw * ph];
    for ly in 1..ph.saturating_sub(1) {
        for lx in 1..pw.saturating_sub(1) {
            let i = ly * pw + lx;
            let sd = signed[i];
            if sd >= -ring_out && sd <= ring_in {
                ring_mask[i] = 1.0;
                for c in 0..3 {
                    padded[i][c] = 0.5 * (original[ly * pw][c] + original[ly * pw + (pw - 1)][c]);
                }
            }
        }
    }
    solve_harmonic_sor(padded, &ring_mask, pw, ph, 96);
}

fn solve_optimal_alpha_scale(
    patch_rgb: &[[f32; 3]],
    a_base: &[f32],
    tx: &[f32],
    ty: &[f32],
    sz: usize,
    logo_val: f32,
) -> f32 {
    let mut best_k = 1.0f32;
    let mut best_loss = f32::INFINITY;
    let mut rec_gray = vec![0.0f32; sz * sz];

    for step in 0..=44 {
        let k = 0.30 + step as f32 * 0.025; // 0.30 ..= 1.40
        for i in 0..(sz * sz) {
            let a = (a_base[i] * k).clamp(0.0, 0.85);
            let inv = 1.0 / (1.0 - a);
            let r = ((patch_rgb[i][0] - a * logo_val) * inv).clamp(0.0, 255.0);
            let g = ((patch_rgb[i][1] - a * logo_val) * inv).clamp(0.0, 255.0);
            let b = ((patch_rgb[i][2] - a * logo_val) * inv).clamp(0.0, 255.0);
            rec_gray[i] = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        }
        let (rgx, rgy) = sobel_xy(&rec_gray, sz, sz);
        let mut dot = 0.0f32;
        for y in 1..(sz - 1) {
            let row = y * sz;
            for x in 1..(sz - 1) {
                let gx = rgx[row + x].clamp(-36.0, 36.0);
                let gy = rgy[row + x].clamp(-36.0, 36.0);
                dot += gx * tx[row + x] + gy * ty[row + x];
            }
        }
        let loss = dot.abs();
        if loss < best_loss {
            best_loss = loss;
            best_k = k;
        }
    }
    best_k
}
