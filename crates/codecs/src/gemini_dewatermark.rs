//! Pure-Rust Gemini corner sparkle/logo watermark removal (`L1`, zero GUI, `unsafe_code = "forbid"`).
//!
//! Uses multi-scale Sobel gradient Normalized Cross-Correlation (NCC) to locate Gemini's 4-point
//! sparkle watermark even on resized/cropped images, then applies adaptive **Reverse Alpha Blending**
//! (`orig = (px - α·255) / (1 - α)`) to restore sharp background details without blurring.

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
        let roi = if params.auto_region {
            detect_gemini_roi(width, height, &rgba, params.corner)
                .unwrap_or_else(|| compute_gemini_roi(width, height, params))
        } else {
            compute_gemini_roi(width, height, params)
        };
        apply_reverse_alpha(width, height, &mut rgba, roi, params.strength);
        return Ok(rgba);
    }

    let roi = compute_gemini_roi(width, height, params);
    apply_harmonic_inpaint(width, height, &mut rgba, roi, params.strength);
    Ok(rgba)
}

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

/// Builds the exact 4-point Gemini sparkle alpha template (`0.0..=0.505`) for any `size × size`.
fn build_gemini_star_alpha(size: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; size * size];
    let half = (size as f32 * 0.5).max(1.0);
    for y in 0..size {
        let ny = ((y as f32 + 0.5) / half - 1.0).abs();
        let x_lim = sample_q1_profile(ny);
        for x in 0..size {
            let nx = ((x as f32 + 0.5) / half - 1.0).abs();
            let y_lim = sample_q1_profile(nx);
            let dy = (y_lim - ny) * half;
            let dx = (x_lim - nx) * half;
            let signed_px = if dx > 0.0 && dy > 0.0 {
                (dx * dy) / (dx * dx + dy * dy + 1e-6).sqrt()
            } else {
                -(dx.min(0.0).powi(2) + dy.min(0.0).powi(2)).sqrt()
            };
            let cov = (signed_px + 0.5).clamp(0.0, 1.0);
            out[y * size + x] = cov * 0.505;
        }
    }
    out
}

fn sobel_xy(gray: &[f32], w: usize, h: usize) -> (Vec<f32>, Vec<f32>) {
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

/// Multi-scale Sobel gradient NCC detector locating Gemini's 4-point sparkle in `corner`.
fn detect_gemini_roi(width: u32, height: u32, rgba: &[u8], corner: GeminiCorner) -> Option<EditCropRect> {
    let cw = (width.min(240)) as usize;
    let ch = (height.min(240)) as usize;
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
            gray[y * cw + x] =
                0.2126 * f32::from(rgba[idx]) + 0.7152 * f32::from(rgba[idx + 1]) + 0.0722 * f32::from(rgba[idx + 2]);
        }
    }
    let (igx, igy) = sobel_xy(&gray, cw, ch);

    // Stage 1: Coarse multi-scale sweep covering both standard (48, 96) and resized images.
    let max_sz = cw.min(ch).saturating_sub(8).min(104);
    let min_sz = ((width.min(height) as usize) / 40).clamp(20, 32).min(max_sz);
    let mut best = (0.0f32, 0usize, 0usize, 0usize); // (score, sz, x, y)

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
                // Gemini places the sparkle symmetrically from the corner (margin_x ≈ margin_y).
                let mx = match corner {
                    GeminiCorner::BottomRight | GeminiCorner::TopRight => cw.saturating_sub(x + sz),
                    GeminiCorner::BottomLeft | GeminiCorner::TopLeft => x,
                };
                let my = match corner {
                    GeminiCorner::BottomRight | GeminiCorner::BottomLeft => ch.saturating_sub(y + sz),
                    GeminiCorner::TopRight | GeminiCorner::TopLeft => y,
                };
                if mx <= 112 && my <= 112 && mx.abs_diff(my) <= 24 {
                    let s = grad_ncc_at(&igx, &igy, cw, &tmpl, x, y);
                    if s > best.0 {
                        best = (s, sz, x, y);
                    }
                }
                x += step;
            }
            y += step;
        }
        sz += 4;
    }

    if best.0 < 0.20 || best.1 < 16 {
        return None;
    }

    // Stage 2: Fine 1px refinement around the winning scale and position.
    let s_lo = best.1.saturating_sub(3).max(16);
    let s_hi = (best.1 + 3).min(cw.min(ch).saturating_sub(4));
    let mut fine = best;
    for s_cand in s_lo..=s_hi {
        let tmpl = StarGradTemplate::new(s_cand);
        let x_lo = best.2.saturating_sub(3).max(1);
        let x_hi = (best.2 + 3).min(cw.saturating_sub(s_cand + 1));
        let y_lo = best.3.saturating_sub(3).max(1);
        let y_hi = (best.3 + 3).min(ch.saturating_sub(s_cand + 1));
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

/// Applies adaptive Reverse Alpha Blending (`orig = (px - α·255) / (1 - α)`) inside `roi`.
fn apply_reverse_alpha(width: u32, height: u32, rgba: &mut [u8], roi: EditCropRect, strength_pct: u8) {
    let sz = roi.width.min(roi.height) as usize;
    if sz < 6 || roi.x + sz as u32 > width || roi.y + sz as u32 > height {
        return;
    }
    let a_base = build_gemini_star_alpha(sz);
    let (tx, ty) = sobel_xy(&a_base, sz, sz);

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
    let best_k = solve_optimal_alpha_scale(&patch_rgb, &a_base, &tx, &ty, sz);
    let strength = f32::from(strength_pct.min(100)) / 100.0;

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
                let rec = ((patch_rgb[i][c] - a * 255.0) * inv).clamp(0.0, 255.0);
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

fn solve_optimal_alpha_scale(patch_rgb: &[[f32; 3]], a_base: &[f32], tx: &[f32], ty: &[f32], sz: usize) -> f32 {
    let mut best_k = 1.0f32;
    let mut best_loss = f32::INFINITY;
    let mut rec_gray = vec![0.0f32; sz * sz];

    for step in 0..=44 {
        let k = 0.30 + step as f32 * 0.025; // 0.30 ..= 1.40
        for i in 0..(sz * sz) {
            let a = (a_base[i] * k).clamp(0.0, 0.85);
            let inv = 1.0 / (1.0 - a);
            let r = ((patch_rgb[i][0] - a * 255.0) * inv).clamp(0.0, 255.0);
            let g = ((patch_rgb[i][1] - a * 255.0) * inv).clamp(0.0, 255.0);
            let b = ((patch_rgb[i][2] - a * 255.0) * inv).clamp(0.0, 255.0);
            rec_gray[i] = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        }
        let (rgx, rgy) = sobel_xy(&rec_gray, sz, sz);
        let mut dot = 0.0f32;
        for y in 1..(sz - 1) {
            let row = y * sz;
            for x in 1..(sz - 1) {
                dot += rgx[row + x] * tx[row + x] + rgy[row + x] * ty[row + x];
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

fn apply_harmonic_inpaint(width: u32, height: u32, rgba: &mut [u8], roi: EditCropRect, strength_pct: u8) {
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
        let alpha = build_gemini_star_alpha(sz);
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
