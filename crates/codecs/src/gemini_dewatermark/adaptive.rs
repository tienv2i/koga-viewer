use super::{
    EditCropRect, GeminiWatermarkParams,
    resized::{build_gemini_star_alpha, sobel_xy},
};
/// Applies adaptive Reverse Alpha Blending (`orig = (px - α·logo) / (1 - α)`) inside `roi`.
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

    for _ in 0..passes {
        let mut patch_rgb = vec![[0.0f32; 3]; sz * sz];
        for y in 0..sz {
            let gy = roi.y as usize + y;
            for x in 0..sz {
                let gx = roi.x as usize + x;
                let idx = (gy * width as usize + gx) * 4;
                patch_rgb[y * sz + x] = [f32::from(rgba[idx]), f32::from(rgba[idx + 1]), f32::from(rgba[idx + 2])];
            }
        }

        // Solve opacity multiplier k that zeroes the residual gradient dot-product with the star template.
        let best_k = solve_optimal_alpha_scale(&patch_rgb, &a_base, &tx, &ty, sz, logo_val) * alpha_mul;

        let mut recovered = vec![[0.0f32; 3]; sz * sz];
        let mut eff_alpha = vec![0.0f32; sz * sz];
        for i in 0..(sz * sz) {
            let a = (a_base[i] * best_k).clamp(0.0, 0.85);
            eff_alpha[i] = a;
            if a < 0.008 {
                recovered[i] = patch_rgb[i];
            } else {
                let inv = 1.0 / (1.0 - a);
                for c in 0..3 {
                    let rec = ((patch_rgb[i][c] - a * logo_val) * inv).clamp(0.0, 255.0);
                    recovered[i][c] = patch_rgb[i][c] * (1.0 - strength) + rec * strength;
                }
            }
        }

        // Gentle 1px de-ringing blend strictly on the thin anti-aliased star perimeter (erases JPEG halos).
        let smoothed = smooth_perimeter_ring(&recovered, &eff_alpha, sz);
        for y in 0..sz {
            let gy = roi.y as usize + y;
            for x in 0..sz {
                let gx = roi.x as usize + x;
                let idx = (gy * width as usize + gx) * 4;
                let px = smoothed[y * sz + x];
                rgba[idx] = px[0].round().clamp(0.0, 255.0) as u8;
                rgba[idx + 1] = px[1].round().clamp(0.0, 255.0) as u8;
                rgba[idx + 2] = px[2].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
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

fn smooth_perimeter_ring(recovered: &[[f32; 3]], alpha: &[f32], sz: usize) -> Vec<[f32; 3]> {
    let mut cur = recovered.to_vec();
    let is_seam = |idx: usize| alpha[idx] > 0.004 && alpha[idx] < 0.38;
    for _ in 0..2 {
        let mut next = cur.clone();
        for y in 1..(sz - 1) {
            for x in 1..(sz - 1) {
                let i = y * sz + x;
                let on_seam = is_seam(i)
                    || (alpha[i] <= 0.004
                        && (alpha[i - 1] > 0.08
                            || alpha[i + 1] > 0.08
                            || alpha[i - sz] > 0.08
                            || alpha[i + sz] > 0.08));
                if !on_seam {
                    continue;
                }
                let mut acc = [0.0f32; 3];
                let mut wsum = 0.0f32;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = (x as i32 + dx) as usize;
                        let ny = (y as i32 + dy) as usize;
                        let ni = ny * sz + nx;
                        if !is_seam(ni) {
                            let w = if dx == 0 || dy == 0 { 1.0 } else { 0.7 };
                            for c in 0..3 {
                                acc[c] += cur[ni][c] * w;
                            }
                            wsum += w;
                        }
                    }
                }
                if wsum > 0.0 {
                    for c in 0..3 {
                        next[i][c] = cur[i][c] * 0.10 + (acc[c] / wsum) * 0.90;
                    }
                }
            }
        }
        cur = next;
    }
    cur
}
