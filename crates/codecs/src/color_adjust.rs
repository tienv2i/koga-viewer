//! Whole-image color adjustments (`L1`, zero GUI): Brightness/Contrast/Exposure/Gamma,
//! Shadows/Highlights, HSV (Hue/Saturation/Value/Vibrance), and White Balance (Temperature/Tint).
//!
//! Pixel channels are processed in a deterministic order matching the `wgpu` WGSL preview shader:
//! 1. **White Balance** (`temperature`, `tint`)
//! 2. **Exposure** (`2^(exposure / 50)`)
//! 3. **Brightness** (`brightness / 100`)
//! 4. **Contrast** around midpoint `128 / 255` (`(contrast + 100) / 100`)
//! 5. **Shadows & Highlights** luminance-weighted lift/recovery
//! 6. **Gamma** (`pow(c, 2^(-gamma / 100))`)
//! 7. **HSV** (`hue`, `value`, `vibrance`) + **Saturation** (Rec.601 luma interpolation)
//!
//! RGB outputs are rounded and clamped to `0..=255`, while source alpha values are preserved verbatim.

use image::RgbaImage;
use photon_image_viewer_engine_core::{EngineError, Result};

use crate::encode::encode_rgba_image;

/// Integer UI parameters (`0` = neutral) for whole-image color adjustments.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColorAdjustParams {
    pub exposure: i16,
    pub brightness: i16,
    pub contrast: i16,
    pub gamma: i16,
    pub highlights: i16,
    pub shadows: i16,
    pub hue: i16,
    pub saturation: i16,
    pub value: i16,
    pub vibrance: i16,
    pub temperature: i16,
    pub tint: i16,
}

impl ColorAdjustParams {
    /// Converts parameters into normalized `[f32; 12]` matching `ShaderImageStage`.
    pub fn to_shader_array(&self) -> [f32; 12] {
        [
            f32::from(self.exposure.clamp(-100, 100)),
            f32::from(self.brightness.clamp(-100, 100)),
            f32::from(self.contrast.clamp(-100, 100)),
            f32::from(self.gamma.clamp(-100, 100)),
            f32::from(self.highlights.clamp(-100, 100)),
            f32::from(self.shadows.clamp(-100, 100)),
            f32::from(self.temperature.clamp(-100, 100)),
            f32::from(self.tint.clamp(-100, 100)),
            f32::from(self.hue.clamp(-180, 180)),
            f32::from(self.saturation.clamp(-100, 100)),
            f32::from(self.value.clamp(-100, 100)),
            f32::from(self.vibrance.clamp(-100, 100)),
        ]
    }
}

fn rgb_to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let h = if delta <= 1e-6 {
        0.0
    } else if (max - r).abs() <= 1e-6 {
        ((g - b) / delta).rem_euclid(6.0) / 6.0
    } else if (max - g).abs() <= 1e-6 {
        (((b - r) / delta) + 2.0) / 6.0
    } else {
        (((r - g) / delta) + 4.0) / 6.0
    };
    let s = if max <= 1e-6 { 0.0 } else { delta / max };
    (h, s, max)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let h6 = h.rem_euclid(1.0) * 6.0;
    let c = v * s;
    let x = c * (1.0 - (h6 % 2.0 - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = match h6 as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (r1 + m, g1 + m, b1 + m)
}

/// Applies all color adjustments to a tightly-packed RGBA8 buffer.
///
/// Source alpha values are preserved unchanged, and RGB outputs are clamped to `0..=255`.
pub fn adjust_color_rgba(width: u32, height: u32, rgba: Vec<u8>, params: &ColorAdjustParams) -> Result<Vec<u8>> {
    let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if rgba.len() != expected {
        return Err(EngineError::Failed("invalid image buffer dimensions".to_string()));
    }
    if *params == ColorAdjustParams::default() {
        return Ok(rgba);
    }

    let temp = f32::from(params.temperature.clamp(-100, 100)) / 100.0 * 0.25;
    let tint = f32::from(params.tint.clamp(-100, 100)) / 100.0 * 0.20;
    let exp_mul = 2.0_f32.powf(f32::from(params.exposure.clamp(-100, 100)) / 50.0);
    let brightness = f32::from(params.brightness.clamp(-100, 100)) / 100.0;
    let contrast = (f32::from(params.contrast.clamp(-100, 100)) + 100.0) / 100.0;
    let highlights = f32::from(params.highlights.clamp(-100, 100)) / 100.0 * 0.35;
    let shadows = f32::from(params.shadows.clamp(-100, 100)) / 100.0 * 0.35;
    let has_tone = params.highlights != 0 || params.shadows != 0;
    let has_gamma = params.gamma != 0;
    let inv_gamma = if has_gamma { 2.0_f32.powf(-f32::from(params.gamma.clamp(-100, 100)) / 100.0) } else { 1.0 };
    let hue_shift = f32::from(params.hue.clamp(-180, 180)) / 360.0;
    let val_mul = (f32::from(params.value.clamp(-100, 100)) + 100.0) / 100.0;
    let vibrance = f32::from(params.vibrance.clamp(-100, 100)) / 100.0;
    let has_hsv = params.hue != 0 || params.value != 0 || params.vibrance != 0;
    let saturation = (f32::from(params.saturation.clamp(-100, 100)) + 100.0) / 100.0;
    let mid = 128.0 / 255.0;

    let mut out = rgba;
    for px in out.as_chunks_mut::<4>().0 {
        let mut r = f32::from(px[0]) / 255.0;
        let mut g = f32::from(px[1]) / 255.0;
        let mut b = f32::from(px[2]) / 255.0;

        // 1. White balance
        r += temp + tint * 0.5;
        g -= tint;
        b += -temp + tint * 0.5;

        // 2. Exposure
        r *= exp_mul;
        g *= exp_mul;
        b *= exp_mul;

        // 3. Brightness & 4. Contrast
        r = (r + brightness - mid) * contrast + mid;
        g = (g + brightness - mid) * contrast + mid;
        b = (b + brightness - mid) * contrast + mid;

        // 5. Shadows & Highlights
        if has_tone {
            let luma =
                (0.299 * r.clamp(0.0, 1.0) + 0.587 * g.clamp(0.0, 1.0) + 0.114 * b.clamp(0.0, 1.0)).clamp(0.0, 1.0);
            let sh_w = (1.0 - luma) * (1.0 - luma);
            let hi_w = luma * luma;
            let delta = shadows * sh_w + highlights * hi_w;
            r += delta;
            g += delta;
            b += delta;
        }

        // 6. Gamma
        if has_gamma {
            r = r.clamp(0.0, 1.0).powf(inv_gamma);
            g = g.clamp(0.0, 1.0).powf(inv_gamma);
            b = b.clamp(0.0, 1.0).powf(inv_gamma);
        }

        // 7. HSV (Hue / Value / Vibrance)
        if has_hsv {
            let (mut h, mut s, mut v) = rgb_to_hsv(r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
            h = (h + hue_shift).rem_euclid(1.0);
            v = (v * val_mul).clamp(0.0, 1.0);
            s = (s * (1.0 + vibrance * (1.0 - s))).clamp(0.0, 1.0);
            (r, g, b) = hsv_to_rgb(h, s, v);
        }

        // 8. Saturation
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        r = luma + (r - luma) * saturation;
        g = luma + (g - luma) * saturation;
        b = luma + (b - luma) * saturation;

        px[0] = (r * 255.0).round().clamp(0.0, 255.0) as u8;
        px[1] = (g * 255.0).round().clamp(0.0, 255.0) as u8;
        px[2] = (b * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    Ok(out)
}

/// Applies color adjustments to an RGBA8 buffer and encodes it into `fmt` (`png`, `jpeg`, `webp`, ...).
pub fn adjust_color_and_encode_rgba(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    params: &ColorAdjustParams,
    fmt: &str,
    quality: u8,
) -> Result<(u32, u32, Vec<u8>)> {
    let out = adjust_color_rgba(width, height, rgba, params)?;
    let img = RgbaImage::from_raw(width, height, out)
        .ok_or_else(|| EngineError::Failed("color adjust buffer mismatch".into()))?;
    let encoded = encode_rgba_image(&img, fmt, quality)?;
    Ok((width, height, encoded))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_is_identity() -> Result<()> {
        let src = vec![10, 20, 30, 77, 200, 150, 50, 0];
        let out = adjust_color_rgba(2, 1, src.clone(), &ColorAdjustParams::default())?;
        assert_eq!(out, src);
        Ok(())
    }

    #[test]
    fn preserves_alpha_and_clamps_extremes() -> Result<()> {
        let high = adjust_color_rgba(
            1,
            1,
            vec![250, 240, 230, 99],
            &ColorAdjustParams { brightness: 100, contrast: 100, saturation: 100, ..Default::default() },
        )?;
        assert_eq!(high, vec![255, 255, 255, 99]);

        let low = adjust_color_rgba(
            1,
            1,
            vec![10, 20, 30, 42],
            &ColorAdjustParams { brightness: -100, contrast: 100, saturation: 100, ..Default::default() },
        )?;
        assert_eq!(low, vec![0, 0, 0, 42]);
        Ok(())
    }

    #[test]
    fn zero_saturation_produces_grayscale_and_preserves_alpha() -> Result<()> {
        let out = adjust_color_rgba(
            1,
            1,
            vec![255, 0, 0, 123],
            &ColorAdjustParams { saturation: -100, ..Default::default() },
        )?;
        assert_eq!(out[0], out[1]);
        assert_eq!(out[1], out[2]);
        assert_eq!(out[0], 76);
        assert_eq!(out[3], 123);
        Ok(())
    }

    #[test]
    fn min_contrast_collapses_to_midpoint_gray() -> Result<()> {
        let out = adjust_color_rgba(
            1,
            1,
            vec![255, 10, 0, 255],
            &ColorAdjustParams { contrast: -100, ..Default::default() },
        )?;
        assert_eq!(out, vec![128, 128, 128, 255]);
        Ok(())
    }

    #[test]
    fn hue_rotation_shifts_red_to_green_and_preserves_alpha() -> Result<()> {
        let out = adjust_color_rgba(1, 1, vec![255, 0, 0, 200], &ColorAdjustParams { hue: 120, ..Default::default() })?;
        assert!(out[1] > 240 && out[0] < 10 && out[2] < 10);
        assert_eq!(out[3], 200);
        Ok(())
    }

    #[test]
    fn temperature_warms_red_and_cools_blue() -> Result<()> {
        let warm = adjust_color_rgba(
            1,
            1,
            vec![128, 128, 128, 255],
            &ColorAdjustParams { temperature: 80, ..Default::default() },
        )?;
        assert!(warm[0] > warm[1] && warm[1] > warm[2]);
        Ok(())
    }

    #[test]
    fn rejects_mismatched_buffer_dimensions() {
        let err = adjust_color_rgba(2, 2, vec![0; 4], &ColorAdjustParams::default());
        assert!(err.is_err());
    }
}
