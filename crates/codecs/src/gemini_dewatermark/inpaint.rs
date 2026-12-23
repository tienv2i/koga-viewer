//! Star-masked harmonic inpainting for Gemini watermark removal (`L1`).

use super::EditCropRect;
use super::resized::build_gemini_star_alpha;

pub(super) fn apply_harmonic_inpaint(width: u32, height: u32, rgba: &mut [u8], roi: EditCropRect, strength_pct: u8) {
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

    let mask = build_star_inpaint_mask(roi, bx0, by0, pw, ph);
    let work = inpaint_harmonic(&patch, &mask, pw, ph);
    let strength = f32::from(strength_pct.min(100)) / 100.0;
    for ly in 1..(ph - 1) {
        let gy = by0 as usize + ly;
        for lx in 1..(pw - 1) {
            let alpha = (mask[ly * pw + lx] * strength).clamp(0.0, 1.0);
            if alpha <= 0.001 {
                continue;
            }
            let gx = bx0 as usize + lx;
            let idx = (gy * width as usize + gx) * 4;
            for c in 0..3 {
                let blended = patch[ly * pw + lx][c] * (1.0 - alpha) + work[ly * pw + lx][c] * alpha;
                rgba[idx + c] = blended.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Builds a dilated 4-point Gemini star mask (`0.0..=1.0`) so concave areas around the star stay untouched.
fn build_star_inpaint_mask(roi: EditCropRect, bx0: u32, by0: u32, pw: usize, ph: usize) -> Vec<f32> {
    let sz = roi.width.min(roi.height).max(4) as usize;
    let star = build_gemini_star_alpha(sz);
    let ox = (roi.x - bx0) as usize;
    let oy = (roi.y - by0) as usize;

    let mut core = vec![0.0f32; pw * ph];
    for sy in 0..sz {
        let ly = oy + sy;
        if ly >= ph {
            continue;
        }
        for sx in 0..sz {
            let lx = ox + sx;
            if lx < pw && star[sy * sz + sx] > 0.015 {
                core[ly * pw + lx] = 1.0;
            }
        }
    }

    // Dilate 2px (1px full + 1px 0.6 feather) to cover anti-aliased & JPEG halo pixels cleanly.
    let mut mask = core.clone();
    for ly in 1..(ph - 1) {
        for lx in 1..(pw - 1) {
            let i = ly * pw + lx;
            if core[i] >= 1.0 {
                continue;
            }
            let mut max_w = 0.0f32;
            for dy in -2i32..=2 {
                let ny = ly as i32 + dy;
                if ny < 0 || ny >= ph as i32 {
                    continue;
                }
                for dx in -2i32..=2 {
                    let nx = lx as i32 + dx;
                    if nx < 0 || nx >= pw as i32 {
                        continue;
                    }
                    if core[ny as usize * pw + nx as usize] >= 1.0 {
                        let d2 = dx * dx + dy * dy;
                        let w = if d2 <= 2 {
                            1.0
                        } else if d2 <= 5 {
                            0.6
                        } else {
                            0.0
                        };
                        max_w = max_w.max(w);
                    }
                }
            }
            mask[i] = max_w;
        }
    }
    // Keep outer 1px border of patch strictly unmasked as Dirichlet boundary condition.
    for lx in 0..pw {
        mask[lx] = 0.0;
        mask[(ph - 1) * pw + lx] = 0.0;
    }
    for ly in 0..ph {
        mask[ly * pw] = 0.0;
        mask[ly * pw + (pw - 1)] = 0.0;
    }
    mask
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

    let iters = (pw.max(ph) * 2).clamp(48, 200);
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
