use super::{EditCropRect, GeminiCorner, clamp_crop_rect};
/// Exact symmetric Q1 boundary profile `y(x)` for Google Gemini's 4-point sparkle (`x = (i + 0.5) / 48.0`).
const GEMINI_Q1_PROFILE: [f32; 49] = [
    1.0000, 0.9875, 0.9365, 0.8704, 0.8125, 0.7636, 0.7189, 0.6801, 0.6417, 0.6070, 0.5744, 0.5432, 0.5162, 0.4884,
    0.4613, 0.4375, 0.4167, 0.3955, 0.3739, 0.3543, 0.3334, 0.3133, 0.2952, 0.2800, 0.2654, 0.2496, 0.2321, 0.2201,
    0.2073, 0.1916, 0.1823, 0.1678, 0.1588, 0.1459, 0.1355, 0.1258, 0.1171, 0.1056, 0.1002, 0.0874, 0.0824, 0.0763,
    0.0660, 0.0616, 0.0564, 0.0471, 0.0428, 0.0288, 0.0000,
];

fn sample_q1_profile(u: f32) -> f32 {
    let t = (u.clamp(0.0, 1.0) * 48.0 - 0.5).clamp(0.0, 48.0);
    let i0 = (t.floor() as usize).min(47);
    let frac = t - i0 as f32;
    GEMINI_Q1_PROFILE[i0] * (1.0 - frac) + GEMINI_Q1_PROFILE[i0 + 1] * frac
}

/// Signed distance in pixels to an axis-aligned 4-point Gemini sparkle boundary (`> 0` inside, `< 0` outside).
pub(super) fn star_signed_distance_rect(x: f32, y: f32, half_w: f32, half_h: f32) -> f32 {
    let hw = half_w.max(1.0);
    let hh = half_h.max(1.0);
    let ny = (y / hh - 1.0).abs();
    let nx = (x / hw - 1.0).abs();
    let x_lim = sample_q1_profile(ny);
    let y_lim = sample_q1_profile(nx);
    let dy = (y_lim - ny) * hh;
    let dx = (x_lim - nx) * hw;
    if dx > 0.0 && dy > 0.0 {
        (dx * dy) / (dx * dx + dy * dy + 1e-6).sqrt()
    } else {
        -(dx.min(0.0).powi(2) + dy.min(0.0).powi(2)).sqrt()
    }
}

/// Builds the exact 4-point Gemini sparkle alpha template (`0.0..=0.505`) for any `w × h`.
pub(super) fn build_gemini_star_alpha_rect(w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; w * h];
    let half_w = (w as f32 * 0.5).max(1.0);
    let half_h = (h as f32 * 0.5).max(1.0);
    for y in 0..h {
        for x in 0..w {
            let signed_px = star_signed_distance_rect(x as f32 + 0.5, y as f32 + 0.5, half_w, half_h);
            let cov = (signed_px + 0.5).clamp(0.0, 1.0);
            out[y * w + x] = cov * 0.505;
        }
    }
    out
}

/// Builds the exact 4-point Gemini sparkle alpha template (`0.0..=0.505`) for any `size × size`.
pub(super) fn build_gemini_star_alpha(size: usize) -> Vec<f32> {
    build_gemini_star_alpha_rect(size, size)
}

pub(super) fn sobel_xy(gray: &[f32], w: usize, h: usize) -> (Vec<f32>, Vec<f32>) {
    let mut gx = vec![0.0f32; w * h];
    let mut gy = vec![0.0f32; w * h];
    if w < 3 || h < 3 {
        return (gx, gy);
    }
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let tl = gray[(y - 1) * w + (x - 1)];
            let tc = gray[(y - 1) * w + x];
            let tr = gray[(y - 1) * w + (x + 1)];
            let ml = gray[y * w + (x - 1)];
            let mr = gray[y * w + (x + 1)];
            let bl = gray[(y + 1) * w + (x - 1)];
            let bc = gray[(y + 1) * w + x];
            let br = gray[(y + 1) * w + (x + 1)];
            gx[y * w + x] = -tl + tr - 2.0 * ml + 2.0 * mr - bl + br;
            gy[y * w + x] = -tl - 2.0 * tc - tr + bl + 2.0 * bc + br;
        }
    }
    (gx, gy)
}

struct StarGradTemplate {
    sz: usize,
    tx: Vec<f32>,
    ty: Vec<f32>,
    norm_x: f32,
    norm_y: f32,
}

impl StarGradTemplate {
    fn new(sz: usize) -> Self {
        let alpha = build_gemini_star_alpha(sz);
        let (mut tx, mut ty) = sobel_xy(&alpha, sz, sz);
        let count = ((sz - 2) * (sz - 2)).max(1) as f32;
        let (mut mx, mut my) = (0.0f32, 0.0f32);
        for y in 1..(sz - 1) {
            let r = y * sz;
            for x in 1..(sz - 1) {
                mx += tx[r + x];
                my += ty[r + x];
            }
        }
        mx /= count;
        my /= count;
        let (mut sq_x, mut sq_y) = (0.0f32, 0.0f32);
        for y in 1..(sz - 1) {
            let r = y * sz;
            for x in 1..(sz - 1) {
                tx[r + x] -= mx;
                ty[r + x] -= my;
                sq_x += tx[r + x] * tx[r + x];
                sq_y += ty[r + x] * ty[r + x];
            }
        }
        Self { sz, tx, ty, norm_x: sq_x.sqrt(), norm_y: sq_y.sqrt() }
    }
}

fn grad_ncc_at(img_gx: &[f32], img_gy: &[f32], cw: usize, tmpl: &StarGradTemplate, ox: usize, oy: usize) -> f32 {
    if tmpl.norm_x < 1e-5 || tmpl.norm_y < 1e-5 {
        return 0.0;
    }
    let sz = tmpl.sz;
    let half = sz / 2;
    let count = ((sz - 2) * (sz - 2)).max(1) as f32;
    let (mut mean_ix, mut mean_iy) = (0.0f32, 0.0f32);
    for y in 1..(sz - 1) {
        let img_row = (oy + y) * cw + ox;
        for x in 1..(sz - 1) {
            mean_ix += img_gx[img_row + x];
            mean_iy += img_gy[img_row + x];
        }
    }
    mean_ix /= count;
    mean_iy /= count;
    let (mut dot_x, mut dot_y, mut sq_x, mut sq_y) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut q_dot = [0.0f32; 4];
    let mut q_sq_i = [0.0f32; 4];
    let mut q_sq_t = [0.0f32; 4];
    for y in 1..(sz - 1) {
        let img_row = (oy + y) * cw + ox;
        let t_row = y * sz;
        let qy = usize::from(y >= half) * 2;
        for x in 1..(sz - 1) {
            let ix = img_gx[img_row + x] - mean_ix;
            let iy = img_gy[img_row + x] - mean_iy;
            let kx = tmpl.tx[t_row + x];
            let ky = tmpl.ty[t_row + x];
            let d = ix * kx + iy * ky;
            dot_x += ix * kx;
            dot_y += iy * ky;
            sq_x += ix * ix;
            sq_y += iy * iy;
            let qi = qy + usize::from(x >= half);
            q_dot[qi] += d;
            q_sq_i[qi] += ix * ix + iy * iy;
            q_sq_t[qi] += kx * kx + ky * ky;
        }
    }
    // Every quadrant of a 4-point Gemini star must positively match its concave arc.
    let mut min_q = 1.0f32;
    for qi in 0..4 {
        let denom = (q_sq_i[qi] * q_sq_t[qi]).sqrt();
        let q_ncc = if denom > 1e-5 { q_dot[qi] / denom } else { 0.0 };
        if q_ncc < min_q {
            min_q = q_ncc;
        }
    }
    if min_q < 0.08 {
        return 0.0;
    }
    let nx = if sq_x > 1e-5 { dot_x / (sq_x.sqrt() * tmpl.norm_x) } else { 0.0 };
    let ny = if sq_y > 1e-5 { dot_y / (sq_y.sqrt() * tmpl.norm_y) } else { 0.0 };
    if nx <= 0.18 || ny <= 0.18 { 0.0 } else { (nx * ny).sqrt() }
}

fn downsample_2x(gray: &[f32], w: usize, h: usize) -> (Vec<f32>, usize, usize) {
    let dw = (w / 2).max(1);
    let dh = (h / 2).max(1);
    let mut out = vec![0.0f32; dw * dh];
    for y in 0..dh {
        let sy = y * 2;
        for x in 0..dw {
            let sx = x * 2;
            out[y * dw + x] = 0.25
                * (gray[sy * w + sx] + gray[sy * w + sx + 1] + gray[(sy + 1) * w + sx] + gray[(sy + 1) * w + sx + 1]);
        }
    }
    (out, dw, dh)
}

#[allow(clippy::too_many_arguments)]
fn coarse_sweep(
    igx: &[f32],
    igy: &[f32],
    cw: usize,
    ch: usize,
    corner: GeminiCorner,
    min_sz: usize,
    max_sz: usize,
    max_margin: usize,
    max_asym: usize,
    sz_step: usize,
) -> (f32, usize, usize, usize) {
    let mut best = (0.0f32, 0usize, 0usize, 0usize);
    let mut sz = min_sz;
    while sz <= max_sz {
        let tmpl = StarGradTemplate::new(sz);
        let max_x = cw.saturating_sub(sz + 2);
        let max_y = ch.saturating_sub(sz + 2);
        let step = if sz >= 48 { 3 } else { 2 };
        let mut y = 2usize;
        while y <= max_y {
            let mut x = 2usize;
            while x <= max_x {
                let mx = match corner {
                    GeminiCorner::BottomRight | GeminiCorner::TopRight => cw.saturating_sub(x + sz),
                    GeminiCorner::BottomLeft | GeminiCorner::TopLeft => x,
                };
                let my = match corner {
                    GeminiCorner::BottomRight | GeminiCorner::BottomLeft => ch.saturating_sub(y + sz),
                    GeminiCorner::TopRight | GeminiCorner::TopLeft => y,
                };
                if mx <= max_margin && my <= max_margin && mx.abs_diff(my) <= max_asym {
                    let s = grad_ncc_at(igx, igy, cw, &tmpl, x, y);
                    if s > best.0 {
                        best = (s, sz, x, y);
                    }
                }
                x += step;
            }
            y += step;
        }
        sz += sz_step;
    }
    best
}

/// Multi-scale Sobel gradient NCC detector with an explicit corner window limit (used by pre-cropped corners).
pub(super) fn detect_gemini_roi_with_limit(
    width: u32,
    height: u32,
    rgba: &[u8],
    corner: GeminiCorner,
    corner_limit: u32,
) -> Option<EditCropRect> {
    let cw = (width.min(corner_limit)) as usize;
    let ch = (height.min(corner_limit)) as usize;
    if cw < 24 || ch < 24 {
        return None;
    }
    let cx0 = match corner {
        GeminiCorner::BottomRight | GeminiCorner::TopRight => width as usize - cw,
        GeminiCorner::BottomLeft | GeminiCorner::TopLeft => 0,
    };
    let cy0 = match corner {
        GeminiCorner::BottomRight | GeminiCorner::BottomLeft => height as usize - ch,
        GeminiCorner::TopRight | GeminiCorner::TopLeft => 0,
    };

    let mut gray = vec![0.0f32; cw * ch];
    for y in 0..ch {
        let gy = cy0 + y;
        for x in 0..cw {
            let gx = cx0 + x;
            let idx = (gy * width as usize + gx) * 4;
            let a = f32::from(rgba[idx + 3]) / 255.0;
            gray[y * cw + x] =
                (0.2126 * f32::from(rgba[idx]) + 0.7152 * f32::from(rgba[idx + 1]) + 0.0722 * f32::from(rgba[idx + 2]))
                    * a;
        }
    }
    let (mut igx, mut igy) = sobel_xy(&gray, cw, ch);
    // Clamp extreme background edges (e.g., black line-art next to white) so they cannot
    // swamp the subtle sparkle gradient in squared-variance NCC.
    for v in &mut igx {
        *v = v.clamp(-36.0, 36.0);
    }
    for v in &mut igy {
        *v = v.clamp(-36.0, 36.0);
    }

    // Stage 1: Coarse multi-scale sweep covering standard, resized, and upscaled images.
    let (best, refine_radius) = if cw > 260 || ch > 260 {
        let (ds_gray, dw, dh) = downsample_2x(&gray, cw, ch);
        let (mut dgx, mut dgy) = sobel_xy(&ds_gray, dw, dh);
        for v in &mut dgx {
            *v = v.clamp(-36.0, 36.0);
        }
        for v in &mut dgy {
            *v = v.clamp(-36.0, 36.0);
        }
        let max_sz = dw.min(dh).saturating_sub(6).min(96);
        let min_sz = 22usize.min(max_sz);
        let ds_best = coarse_sweep(&dgx, &dgy, dw, dh, corner, min_sz, max_sz, 148, 24, 2);
        ((ds_best.0, ds_best.1 * 2, ds_best.2 * 2, ds_best.3 * 2), 4usize)
    } else {
        let max_sz = cw.min(ch).saturating_sub(8).min(104);
        let min_sz = ((width.min(height) as usize) / 40).clamp(20, 32).min(max_sz);
        (coarse_sweep(&igx, &igy, cw, ch, corner, min_sz, max_sz, 112, 24, 4), 3usize)
    };

    if best.0 < 0.20 || best.1 < 16 {
        return None;
    }

    // Stage 2: Fine 1px refinement around the winning scale and position.
    let s_lo = best.1.saturating_sub(refine_radius).max(16);
    let s_hi = (best.1 + refine_radius).min(cw.min(ch).saturating_sub(4));
    let mut fine = (0.0f32, best.1, best.2, best.3);
    for s_cand in s_lo..=s_hi {
        let tmpl = StarGradTemplate::new(s_cand);
        let x_lo = best.2.saturating_sub(refine_radius).max(1);
        let x_hi = (best.2 + refine_radius).min(cw.saturating_sub(s_cand + 1));
        let y_lo = best.3.saturating_sub(refine_radius).max(1);
        let y_hi = (best.3 + refine_radius).min(ch.saturating_sub(s_cand + 1));
        for y in y_lo..=y_hi {
            for x in x_lo..=x_hi {
                let sc = grad_ncc_at(&igx, &igy, cw, &tmpl, x, y);
                if sc > fine.0 {
                    fine = (sc, s_cand, x, y);
                }
            }
        }
    }

    if fine.0 < 0.25 {
        return None;
    }

    let roi = EditCropRect {
        x: (cx0 + fine.2) as u32,
        y: (cy0 + fine.3) as u32,
        width: fine.1 as u32,
        height: fine.1 as u32,
    };
    Some(clamp_crop_rect(roi, width, height))
}
