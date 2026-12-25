//! Pure-Rust image denoise algorithms (`L1`, zero GUI, `unsafe_code = "forbid"`).
//!
//! Provides three `O(W·H)` alpha-safe YCbCr algorithms:
//! - `Fast`: self-guided edge-preserving filter on luma + chroma smoothing
//! - `Despeckle`: adaptive 3×3 median outlier removal (salt-and-pepper / hot pixels)
//! - `Balanced`: 2-level Haar wavelet soft-thresholding on luma + chroma smoothing

use image::RgbaImage;
use photon_image_viewer_engine_core::{EngineError, Result};

use crate::encode::encode_rgba_image;

/// Pure-Rust denoise algorithm preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DenoiseMethod {
    /// Edge-preserving Guided Filter on luma paired with strong chroma smoothing.
    #[default]
    Fast,
    /// Adaptive 3×3 median filter targeting salt-and-pepper and isolated hot pixels.
    Despeckle,
    /// 2-level Haar wavelet soft-thresholding on luma paired with chroma smoothing.
    Balanced,
}

/// Parameters controlling RGBA8 image denoising.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DenoiseParams {
    pub method: DenoiseMethod,
    /// Luma denoising strength (`0..=100`, default `30`).
    pub luma: u8,
    /// Chroma denoising strength (`0..=100`, default `55`).
    pub chroma: u8,
    /// Subtle high-frequency detail recovery (`0..=100`, default `20`).
    pub detail: u8,
    /// Overall blend factor with original pixels (`0..=100`, default `100`).
    pub strength: u8,
}

impl Default for DenoiseParams {
    fn default() -> Self {
        Self { method: DenoiseMethod::Fast, luma: 30, chroma: 55, detail: 20, strength: 100 }
    }
}

/// Applies the configured denoise algorithm to a tightly-packed RGBA8 buffer while preserving alpha.
pub fn denoise_rgba(width: u32, height: u32, rgba: Vec<u8>, params: &DenoiseParams) -> Result<Vec<u8>> {
    let w = width as usize;
    let h = height as usize;
    let expected = w.saturating_mul(h).saturating_mul(4);
    if rgba.len() != expected {
        return Err(EngineError::Failed("invalid image buffer dimensions".to_string()));
    }
    if w < 4 || h < 4 || params.strength == 0 || (params.luma == 0 && params.chroma == 0) {
        return Ok(rgba);
    }

    let (orig_y, orig_cb, orig_cr) = rgba_to_ycbcr(&rgba);
    let (mut out_y, out_cb, out_cr) = match params.method {
        DenoiseMethod::Fast => {
            let dy = guided_luma(&orig_y, w, h, params.luma);
            let dcb = smooth_chroma(&orig_cb, w, h, params.chroma);
            let dcr = smooth_chroma(&orig_cr, w, h, params.chroma);
            (dy, dcb, dcr)
        }
        DenoiseMethod::Despeckle => {
            let dy = adaptive_median_plane(&orig_y, w, h, params.luma);
            let dcb = if params.chroma > 0 { adaptive_median_plane(&orig_cb, w, h, params.chroma) } else { orig_cb };
            let dcr = if params.chroma > 0 { adaptive_median_plane(&orig_cr, w, h, params.chroma) } else { orig_cr };
            (dy, dcb, dcr)
        }
        DenoiseMethod::Balanced => {
            let dy = wavelet_denoise_luma(&orig_y, w, h, params.luma);
            let dcb = smooth_chroma(&orig_cb, w, h, params.chroma);
            let dcr = smooth_chroma(&orig_cr, w, h, params.chroma);
            (dy, dcb, dcr)
        }
    };

    if params.detail > 0 && params.method != DenoiseMethod::Despeckle {
        let amt = f32::from(params.detail.min(100)) / 100.0 * 0.45;
        let blurred = box_blur_plane(&out_y, w, h, 1);
        for i in 0..out_y.len() {
            let hp = out_y[i] - blurred[i];
            out_y[i] = (out_y[i] + hp * amt).clamp(0.0, 255.0);
        }
    }

    let mix = f32::from(params.strength.min(100)) / 100.0;
    Ok(ycbcr_to_rgba_mix(&rgba, &out_y, &out_cb, &out_cr, mix))
}

/// Denoises an RGBA8 buffer and encodes it into `fmt` (`png`, `jpeg`, `webp`, ...).
pub fn denoise_and_encode_rgba(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    params: &DenoiseParams,
    fmt: &str,
    quality: u8,
) -> Result<(u32, u32, Vec<u8>)> {
    let out = denoise_rgba(width, height, rgba, params)?;
    let img =
        RgbaImage::from_raw(width, height, out).ok_or_else(|| EngineError::Failed("denoise buffer mismatch".into()))?;
    let encoded = encode_rgba_image(&img, fmt, quality)?;
    Ok((width, height, encoded))
}

/// Estimates a suggested `luma` strength (`0..=100`) using MAD of a 3×3 Laplacian operator.
pub fn estimate_noise_level(width: u32, height: u32, rgba: &[u8]) -> u8 {
    let w = width as usize;
    let h = height as usize;
    if w < 4 || h < 4 || rgba.len() < w.saturating_mul(h).saturating_mul(4) {
        return 0;
    }
    let (y, _, _) = rgba_to_ycbcr(&rgba[..w * h * 4]);
    let stride_y = (h / 128).max(1);
    let stride_x = (w / 128).max(1);
    let mut samples = Vec::with_capacity(16_384);
    for row in (1..h - 1).step_by(stride_y) {
        for col in (1..w - 1).step_by(stride_x) {
            let idx = row * w + col;
            if rgba[idx * 4 + 3] == 0 {
                continue;
            }
            let lap = 4.0 * y[idx] - y[idx - 1] - y[idx + 1] - y[idx - w] - y[idx + w];
            samples.push(lap.abs());
        }
    }
    if samples.is_empty() {
        return 0;
    }
    let mid = samples.len() / 2;
    samples.select_nth_unstable_by(mid, |a, b| a.total_cmp(b));
    let mad = samples[mid];
    // For Laplacian kernel on i.i.d. Gaussian noise, std(lap) ≈ sqrt(20)*sigma; MAD ≈ 0.6745*std.
    let sigma = mad / (0.6745 * 20.0_f32.sqrt());
    (sigma * 3.0).round().clamp(5.0, 95.0) as u8
}

fn rgba_to_ycbcr(rgba: &[u8]) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let n = rgba.len() / 4;
    let mut y = Vec::with_capacity(n);
    let mut cb = Vec::with_capacity(n);
    let mut cr = Vec::with_capacity(n);
    for px in rgba.as_chunks::<4>().0 {
        let r = f32::from(px[0]);
        let g = f32::from(px[1]);
        let b = f32::from(px[2]);
        y.push(0.299 * r + 0.587 * g + 0.114 * b);
        cb.push(128.0 - 0.168_736 * r - 0.331_264 * g + 0.5 * b);
        cr.push(128.0 + 0.5 * r - 0.418_688 * g - 0.081_312 * b);
    }
    (y, cb, cr)
}

fn ycbcr_to_rgba_mix(orig: &[u8], y: &[f32], cb: &[f32], cr: &[f32], mix: f32) -> Vec<u8> {
    let mut out = orig.to_vec();
    for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if px[3] == 0 {
            continue;
        }
        let ly = y[i];
        let lcb = cb[i] - 128.0;
        let lcr = cr[i] - 128.0;
        let dr = (ly + 1.402 * lcr).clamp(0.0, 255.0);
        let dg = (ly - 0.344_136 * lcb - 0.714_136 * lcr).clamp(0.0, 255.0);
        let db = (ly + 1.772 * lcb).clamp(0.0, 255.0);
        px[0] = (f32::from(px[0]) * (1.0 - mix) + dr * mix).round().clamp(0.0, 255.0) as u8;
        px[1] = (f32::from(px[1]) * (1.0 - mix) + dg * mix).round().clamp(0.0, 255.0) as u8;
        px[2] = (f32::from(px[2]) * (1.0 - mix) + db * mix).round().clamp(0.0, 255.0) as u8;
    }
    out
}

fn box_blur_plane(src: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    if radius == 0 || w == 0 || h == 0 {
        return src.to_vec();
    }
    let mut tmp = vec![0.0f32; w * h];
    let mut dst = vec![0.0f32; w * h];
    // Horizontal pass with clamped border.
    for row in 0..h {
        let base = row * w;
        let mut sum = 0.0f32;
        for dx in 0..=radius {
            let cx = dx.min(w - 1);
            sum += src[base + cx];
        }
        sum += src[base] * (radius as f32);
        let win = (radius * 2 + 1) as f32;
        for col in 0..w {
            tmp[base + col] = sum / win;
            let add_x = (col + radius + 1).min(w - 1);
            let sub_x = col.saturating_sub(radius);
            sum += src[base + add_x] - src[base + sub_x];
        }
    }
    // Vertical pass with clamped border.
    let win = (radius * 2 + 1) as f32;
    for col in 0..w {
        let mut sum = 0.0f32;
        for dy in 0..=radius {
            let cy = dy.min(h - 1);
            sum += tmp[cy * w + col];
        }
        sum += tmp[col] * (radius as f32);
        for row in 0..h {
            dst[row * w + col] = sum / win;
            let add_y = (row + radius + 1).min(h - 1);
            let sub_y = row.saturating_sub(radius);
            sum += tmp[add_y * w + col] - tmp[sub_y * w + col];
        }
    }
    dst
}

fn guided_luma(src: &[f32], w: usize, h: usize, amount: u8) -> Vec<f32> {
    if amount == 0 {
        return src.to_vec();
    }
    let radius = if amount >= 65 { 3 } else { 2 };
    let norm = f32::from(amount.min(100)) / 100.0;
    let eps = 25.0 + norm * norm * 1600.0;
    let sq: Vec<f32> = src.iter().map(|&v| v * v).collect();
    let mean_i = box_blur_plane(src, w, h, radius);
    let mean_ii = box_blur_plane(&sq, w, h, radius);

    let mut a = vec![0.0f32; w * h];
    let mut b = vec![0.0f32; w * h];
    for i in 0..src.len() {
        let var = (mean_ii[i] - mean_i[i] * mean_i[i]).max(0.0);
        let ai = var / (var + eps);
        a[i] = ai;
        b[i] = (1.0 - ai) * mean_i[i];
    }
    let mean_a = box_blur_plane(&a, w, h, radius);
    let mean_b = box_blur_plane(&b, w, h, radius);
    let mut out = Vec::with_capacity(src.len());
    for i in 0..src.len() {
        out.push((mean_a[i] * src[i] + mean_b[i]).clamp(0.0, 255.0));
    }
    out
}

fn smooth_chroma(src: &[f32], w: usize, h: usize, amount: u8) -> Vec<f32> {
    if amount == 0 {
        return src.to_vec();
    }
    let radius = if amount >= 60 { 3 } else { 2 };
    let norm = f32::from(amount.min(100)) / 100.0;
    let blurred = box_blur_plane(src, w, h, radius);
    src.iter().zip(blurred).map(|(&o, b)| o * (1.0 - norm) + b * norm).collect()
}

fn adaptive_median_plane(src: &[f32], w: usize, h: usize, amount: u8) -> Vec<f32> {
    if amount == 0 {
        return src.to_vec();
    }
    // Lower threshold removes more outliers as slider increases.
    let threshold = (1.0 - f32::from(amount.min(100)) / 100.0) * 32.0 + 2.0;
    let mut out = src.to_vec();
    let mut win = [0.0f32; 9];
    for row in 0..h {
        let y0 = row.saturating_sub(1);
        let y2 = (row + 1).min(h - 1);
        for col in 0..w {
            let x0 = col.saturating_sub(1);
            let x2 = (col + 1).min(w - 1);
            win[0] = src[y0 * w + x0];
            win[1] = src[y0 * w + col];
            win[2] = src[y0 * w + x2];
            win[3] = src[row * w + x0];
            win[4] = src[row * w + col];
            win[5] = src[row * w + x2];
            win[6] = src[y2 * w + x0];
            win[7] = src[y2 * w + col];
            win[8] = src[y2 * w + x2];
            win.sort_by(|a, b| a.total_cmp(b));
            let med = win[4];
            let orig = src[row * w + col];
            if (orig - med).abs() > threshold {
                out[row * w + col] = med;
            }
        }
    }
    out
}

fn wavelet_denoise_luma(src: &[f32], w: usize, h: usize, amount: u8) -> Vec<f32> {
    if amount == 0 || w < 4 || h < 4 {
        return src.to_vec();
    }
    let thresh = f32::from(amount.min(100)) * 0.45;
    let mut cur = src.to_vec();
    haar_pass_rows(&mut cur, w, h, thresh);
    haar_pass_cols(&mut cur, w, h, thresh);
    cur
}

#[inline]
fn soft_threshold(v: f32, t: f32) -> f32 {
    if v > t {
        v - t
    } else if v < -t {
        v + t
    } else {
        0.0
    }
}

fn haar_pass_rows(buf: &mut [f32], w: usize, h: usize, thresh: f32) {
    let pairs = w / 2;
    let inv_sqrt2 = std::f32::consts::FRAC_1_SQRT_2;
    for row in 0..h {
        let base = row * w;
        for p in 0..pairs {
            let a = buf[base + p * 2];
            let b = buf[base + p * 2 + 1];
            let approx = (a + b) * inv_sqrt2;
            let detail = soft_threshold((a - b) * inv_sqrt2, thresh);
            buf[base + p * 2] = ((approx + detail) * inv_sqrt2).clamp(0.0, 255.0);
            buf[base + p * 2 + 1] = ((approx - detail) * inv_sqrt2).clamp(0.0, 255.0);
        }
    }
}

fn haar_pass_cols(buf: &mut [f32], w: usize, h: usize, thresh: f32) {
    let pairs = h / 2;
    let inv_sqrt2 = std::f32::consts::FRAC_1_SQRT_2;
    for col in 0..w {
        for p in 0..pairs {
            let i0 = p * 2 * w + col;
            let i1 = (p * 2 + 1) * w + col;
            let a = buf[i0];
            let b = buf[i1];
            let approx = (a + b) * inv_sqrt2;
            let detail = soft_threshold((a - b) * inv_sqrt2, thresh);
            buf[i0] = ((approx + detail) * inv_sqrt2).clamp(0.0, 255.0);
            buf[i1] = ((approx - detail) * inv_sqrt2).clamp(0.0, 255.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mse(a: &[u8], b: &[u8]) -> f64 {
        let mut sum = 0.0f64;
        let mut count = 0u64;
        for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
            for c in 0..3 {
                let d = f64::from(pa[c]) - f64::from(pb[c]);
                sum += d * d;
                count += 1;
            }
        }
        sum / (count.max(1) as f64)
    }

    fn clean_gradient(w: usize, h: usize) -> Vec<u8> {
        let mut out = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                out[i] = (x * 2) as u8;
                out[i + 1] = (y * 2) as u8;
                out[i + 2] = 128;
                out[i + 3] = 255;
            }
        }
        out
    }

    fn add_deterministic_noise(clean: &[u8], amp: i16) -> Vec<u8> {
        let mut out = clean.to_vec();
        let mut seed = 0x1234_5678u32;
        for px in out.as_chunks_mut::<4>().0 {
            for ch in &mut px[..3] {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let r = ((seed >> 16) as i32 % (2 * i32::from(amp) + 1)) - i32::from(amp);
                *ch = (i32::from(*ch) + r).clamp(0, 255) as u8;
            }
        }
        out
    }

    #[test]
    fn fast_and_balanced_reduce_noise_mse_and_estimator_tracks_noise() -> Result<()> {
        let (w, h) = (64, 64);
        let clean = clean_gradient(w, h);
        let noisy = add_deterministic_noise(&clean, 24);
        let est_clean = estimate_noise_level(w as u32, h as u32, &clean);
        let est_noisy = estimate_noise_level(w as u32, h as u32, &noisy);
        assert!(est_noisy > est_clean, "noisy={est_noisy} should exceed clean={est_clean}");

        let base_mse = mse(&clean, &noisy);
        let fast = denoise_rgba(w as u32, h as u32, noisy.clone(), &DenoiseParams::default())?;
        assert!(mse(&clean, &fast) < base_mse, "fast denoise must reduce MSE");

        let balanced = denoise_rgba(
            w as u32,
            h as u32,
            noisy,
            &DenoiseParams { method: DenoiseMethod::Balanced, luma: 45, chroma: 55, detail: 15, strength: 100 },
        )?;
        assert!(mse(&clean, &balanced) < base_mse, "balanced denoise must reduce MSE");
        Ok(())
    }

    #[test]
    fn despeckle_removes_salt_and_pepper_and_preserves_transparent_pixels() -> Result<()> {
        let (w, h) = (32, 32);
        let clean = clean_gradient(w, h);
        let mut noisy = clean.clone();
        for p in [(5, 5), (12, 10), (20, 18), (27, 25)] {
            let i = (p.1 * w + p.0) * 4;
            noisy[i] = 255;
            noisy[i + 1] = 255;
            noisy[i + 2] = 255;
        }
        noisy[3] = 0; // transparent corner pixel
        let out = denoise_rgba(
            w as u32,
            h as u32,
            noisy.clone(),
            &DenoiseParams { method: DenoiseMethod::Despeckle, luma: 80, chroma: 80, detail: 0, strength: 100 },
        )?;
        assert!(mse(&clean, &out) < mse(&clean, &noisy));
        assert_eq!(out[3], 0);
        assert_eq!(&out[0..3], &noisy[0..3]);
        Ok(())
    }
}
