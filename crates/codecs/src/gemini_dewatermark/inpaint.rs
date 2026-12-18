use super::EditCropRect;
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

    let cx = (roi.x - bx0) as f32 + roi.width as f32 * 0.5;
    let cy = (roi.y - by0) as f32 + roi.height as f32 * 0.5;
    let rx = (roi.width as f32 * 0.5).max(1.0);
    let ry = (roi.height as f32 * 0.5).max(1.0);
    let mut mask = vec![0.0f32; pw * ph];
    for ly in 1..(ph - 1) {
        for lx in 1..(pw - 1) {
            let nx = ((lx as f32 + 0.5 - cx) / rx).abs();
            let ny = ((ly as f32 + 0.5 - cy) / ry).abs();
            let radial = (nx * nx + ny * ny).sqrt();
            mask[ly * pw + lx] = if radial <= 0.85 {
                1.0
            } else if radial < 1.0 {
                (1.0 - radial) / 0.15
            } else {
                0.0
            };
        }
    }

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
