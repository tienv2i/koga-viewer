//! Non-destructive Quick Edit pixel pipeline (`L1`, zero GUI): rotate, flip, crop, resize, and padding.

use image::imageops::{FilterType, crop_imm, flip_horizontal, flip_vertical, overlay, resize};
use image::{Rgba, RgbaImage};
use photon_image_viewer_engine_core::{EngineError, Result};
use serde::{Deserialize, Serialize};

use crate::encode::{encode_rgba_image, rotate_rgba_quadrant};

/// Axis-aligned crop rectangle in pixels (applied after rotate/flip).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditCropRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// How Resize handles target dimensions and optional padding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResizeFitMode {
    /// Resize directly to target `width x height` without padding.
    #[default]
    Scale,
    /// Scale image proportionally to fit inside target `width x height` and fill remaining space with padding.
    FitPad,
    /// Resize image to target `width x height` (or keep original) and add explicit margins around it.
    AddPad,
}

/// 9-point placement anchor for `FitPad` compositing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor9 {
    TopLeft,
    TopCenter,
    TopRight,
    MiddleLeft,
    #[default]
    Center,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl Anchor9 {
    pub const ALL: &'static [Self] = &[
        Self::TopLeft,
        Self::TopCenter,
        Self::TopRight,
        Self::MiddleLeft,
        Self::Center,
        Self::MiddleRight,
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
    ];

    /// Computes `(x, y)` top-left placement of `inner` inside `canvas`.
    pub fn offset(self, canvas_w: u32, canvas_h: u32, inner_w: u32, inner_h: u32) -> (u32, u32) {
        let dx = canvas_w.saturating_sub(inner_w);
        let dy = canvas_h.saturating_sub(inner_h);
        let x = match self {
            Self::TopLeft | Self::MiddleLeft | Self::BottomLeft => 0,
            Self::TopCenter | Self::Center | Self::BottomCenter => dx / 2,
            Self::TopRight | Self::MiddleRight | Self::BottomRight => dx,
        };
        let y = match self {
            Self::TopLeft | Self::TopCenter | Self::TopRight => 0,
            Self::MiddleLeft | Self::Center | Self::MiddleRight => dy / 2,
            Self::BottomLeft | Self::BottomCenter | Self::BottomRight => dy,
        };
        (x, y)
    }
}

/// Background fill used for padding regions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PadFill {
    #[default]
    Transparent,
    Solid([u8; 4]),
}

impl PadFill {
    pub const fn to_rgba(self) -> [u8; 4] {
        match self {
            Self::Transparent => [0, 0, 0, 0],
            Self::Solid(rgba) => rgba,
        }
    }
}

/// Explicit per-side padding margins in pixels (used by [`ResizeFitMode::AddPad`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PadMargins {
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    pub left: u32,
}

impl PadMargins {
    pub const fn uniform(px: u32) -> Self {
        Self { top: px, right: px, bottom: px, left: px }
    }

    pub const fn is_zero(self) -> bool {
        self.top == 0 && self.right == 0 && self.bottom == 0 && self.left == 0
    }
}

/// Resampling filter used when resizing pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResampleFilter {
    #[default]
    Lanczos3,
    Triangle,
    Nearest,
}

impl ResampleFilter {
    const fn to_image_filter(self) -> FilterType {
        match self {
            Self::Lanczos3 => FilterType::Lanczos3,
            Self::Triangle => FilterType::Triangle,
            Self::Nearest => FilterType::Nearest,
        }
    }
}

/// Canonical non-destructive Quick Edit recipe (`Rotate/Flip -> Crop -> Resize -> Pad`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuickEditPipeline {
    pub quarter_turns: u8,
    pub flip_h: bool,
    pub flip_v: bool,
    pub crop: Option<EditCropRect>,
    pub resize_width: Option<u32>,
    pub resize_height: Option<u32>,
    pub fit_mode: ResizeFitMode,
    pub anchor: Anchor9,
    pub pad_margins: PadMargins,
    pub pad_fill: PadFill,
    pub filter: ResampleFilter,
}

impl QuickEditPipeline {
    /// Returns `true` if no transform, crop, resize, or padding operation would alter the source image.
    pub fn is_identity(&self, src_w: u32, src_h: u32) -> bool {
        let (rot_w, rot_h) = rotated_dimensions(src_w, src_h, self.quarter_turns);
        let crop_identity = match self.crop {
            None => true,
            Some(c) => c.x == 0 && c.y == 0 && c.width >= rot_w && c.height >= rot_h,
        };
        let resize_identity =
            self.resize_width.is_none_or(|w| w == rot_w) && self.resize_height.is_none_or(|h| h == rot_h);
        let pad_identity = match self.fit_mode {
            ResizeFitMode::Scale => true,
            ResizeFitMode::FitPad => resize_identity,
            ResizeFitMode::AddPad => self.pad_margins.is_zero(),
        };
        self.quarter_turns.is_multiple_of(4)
            && !self.flip_h
            && !self.flip_v
            && crop_identity
            && resize_identity
            && pad_identity
    }
}

/// Computes dimensions after clockwise `quarter_turns * 90` rotation.
pub const fn rotated_dimensions(src_w: u32, src_h: u32, quarter_turns: u8) -> (u32, u32) {
    if quarter_turns % 2 == 1 { (src_h, src_w) } else { (src_w, src_h) }
}

/// Clamps `crop` to fit inside `(bounds_w, bounds_h)` with at least `1x1` dimensions.
pub fn clamp_crop_rect(crop: EditCropRect, bounds_w: u32, bounds_h: u32) -> EditCropRect {
    let bw = bounds_w.max(1);
    let bh = bounds_h.max(1);
    let x = crop.x.min(bw.saturating_sub(1));
    let y = crop.y.min(bh.saturating_sub(1));
    let w = crop.width.max(1).min(bw.saturating_sub(x));
    let h = crop.height.max(1).min(bh.saturating_sub(y));
    EditCropRect { x, y, width: w, height: h }
}

/// Computes the exact `(output_width, output_height)` of `pipe` without allocating pixel buffers.
pub fn compute_output_dimensions(src_w: u32, src_h: u32, pipe: &QuickEditPipeline) -> (u32, u32) {
    let (rot_w, rot_h) = rotated_dimensions(src_w.max(1), src_h.max(1), pipe.quarter_turns);
    let (crop_w, crop_h) = match pipe.crop {
        Some(rect) => {
            let c = clamp_crop_rect(rect, rot_w, rot_h);
            (c.width, c.height)
        }
        None => (rot_w, rot_h),
    };
    let target_w = pipe.resize_width.unwrap_or(crop_w).max(1);
    let target_h = pipe.resize_height.unwrap_or(crop_h).max(1);
    match pipe.fit_mode {
        ResizeFitMode::Scale | ResizeFitMode::FitPad => (target_w, target_h),
        ResizeFitMode::AddPad => (
            target_w.saturating_add(pipe.pad_margins.left).saturating_add(pipe.pad_margins.right).max(1),
            target_h.saturating_add(pipe.pad_margins.top).saturating_add(pipe.pad_margins.bottom).max(1),
        ),
    }
}

/// Computes the scaled inner `(w, h)` and `(x, y)` offset inside `(target_w, target_h)` for `FitPad`.
pub fn compute_fit_pad_rect(
    src_w: u32,
    src_h: u32,
    target_w: u32,
    target_h: u32,
    anchor: Anchor9,
) -> (u32, u32, u32, u32) {
    let sw = f64::from(src_w.max(1));
    let sh = f64::from(src_h.max(1));
    let tw = f64::from(target_w.max(1));
    let th = f64::from(target_h.max(1));
    let scale = (tw / sw).min(th / sh);
    let inner_w = ((sw * scale).round() as u32).clamp(1, target_w.max(1));
    let inner_h = ((sh * scale).round() as u32).clamp(1, target_h.max(1));
    let (ox, oy) = anchor.offset(target_w.max(1), target_h.max(1), inner_w, inner_h);
    (ox, oy, inner_w, inner_h)
}

/// Applies the full non-destructive [`QuickEditPipeline`] to raw RGBA8 pixels, returning `(w, h, rgba8)`.
pub fn apply_quick_edit_rgba(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    pipe: &QuickEditPipeline,
) -> Result<(u32, u32, Vec<u8>)> {
    let mut img = RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| EngineError::Failed("invalid image buffer dimensions".to_string()))?;

    // 1. Rotate 90-degree increments
    let q = u32::from(pipe.quarter_turns % 4);
    if q != 0 {
        img = rotate_rgba_quadrant(img, q);
    }

    // 2. Flip
    if pipe.flip_h {
        img = flip_horizontal(&img);
    }
    if pipe.flip_v {
        img = flip_vertical(&img);
    }

    // 3. Crop
    if let Some(rect) = pipe.crop {
        let c = clamp_crop_rect(rect, img.width(), img.height());
        if c.x > 0 || c.y > 0 || c.width < img.width() || c.height < img.height() {
            img = crop_imm(&img, c.x, c.y, c.width, c.height).to_image();
        }
    }

    // 4. Resize + Padding
    let cur_w = img.width().max(1);
    let cur_h = img.height().max(1);
    let target_w = pipe.resize_width.unwrap_or(cur_w).max(1);
    let target_h = pipe.resize_height.unwrap_or(cur_h).max(1);
    let filter = pipe.filter.to_image_filter();
    let bg = Rgba(pipe.pad_fill.to_rgba());

    img = match pipe.fit_mode {
        ResizeFitMode::Scale => {
            if target_w != cur_w || target_h != cur_h {
                resize(&img, target_w, target_h, filter)
            } else {
                img
            }
        }
        ResizeFitMode::FitPad => {
            let (ox, oy, inner_w, inner_h) = compute_fit_pad_rect(cur_w, cur_h, target_w, target_h, pipe.anchor);
            let scaled =
                if inner_w != cur_w || inner_h != cur_h { resize(&img, inner_w, inner_h, filter) } else { img };
            if inner_w == target_w && inner_h == target_h {
                scaled
            } else {
                let mut canvas = RgbaImage::from_pixel(target_w, target_h, bg);
                overlay(&mut canvas, &scaled, i64::from(ox), i64::from(oy));
                canvas
            }
        }
        ResizeFitMode::AddPad => {
            let base =
                if target_w != cur_w || target_h != cur_h { resize(&img, target_w, target_h, filter) } else { img };
            if pipe.pad_margins.is_zero() {
                base
            } else {
                let out_w = target_w.saturating_add(pipe.pad_margins.left).saturating_add(pipe.pad_margins.right);
                let out_h = target_h.saturating_add(pipe.pad_margins.top).saturating_add(pipe.pad_margins.bottom);
                let mut canvas = RgbaImage::from_pixel(out_w.max(1), out_h.max(1), bg);
                overlay(&mut canvas, &base, i64::from(pipe.pad_margins.left), i64::from(pipe.pad_margins.top));
                canvas
            }
        }
    };

    let (out_w, out_h) = img.dimensions();
    Ok((out_w, out_h, img.into_raw()))
}

/// Applies [`QuickEditPipeline`] and encodes into `fmt` (`png`, `jpeg`, `webp`, `bmp`, `tiff`, `pdf`).
pub fn apply_quick_edit_and_encode(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    pipe: &QuickEditPipeline,
    fmt: &str,
    quality: u8,
) -> Result<(u32, u32, Vec<u8>)> {
    let (out_w, out_h, out_rgba) = apply_quick_edit_rgba(width, height, rgba, pipe)?;
    let img = RgbaImage::from_raw(out_w, out_h, out_rgba)
        .ok_or_else(|| EngineError::Failed("invalid edited image dimensions".to_string()))?;
    let bytes = encode_rgba_image(&img, fmt, quality)?;
    Ok((out_w, out_h, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_2x2() -> (u32, u32, Vec<u8>) {
        // (0,0)=R, (1,0)=G, (0,1)=B, (1,1)=W
        (
            2,
            2,
            vec![
                255, 0, 0, 255, 0, 255, 0, 255, // row 0
                0, 0, 255, 255, 255, 255, 255, 255, // row 1
            ],
        )
    }

    #[test]
    fn rotate_and_flip_pipeline() -> Result<()> {
        let (w, h, rgba) = sample_2x2();
        let pipe = QuickEditPipeline { quarter_turns: 1, flip_h: true, ..Default::default() };
        let (ow, oh, out) = apply_quick_edit_rgba(w, h, rgba, &pipe)?;
        assert_eq!((ow, oh), (2, 2));
        // Rotate 90 CW: row0=[B,R], row1=[W,G]; then flip_h: row0=[R,B], row1=[G,W]
        assert_eq!(&out[0..4], &[255, 0, 0, 255]);
        assert_eq!(&out[4..8], &[0, 0, 255, 255]);
        Ok(())
    }

    #[test]
    fn fit_pad_centers_and_fills_padding() -> Result<()> {
        let rgba = [200, 100, 50, 255].repeat(4 * 2); // 4x2 landscape
        let pipe = QuickEditPipeline {
            resize_width: Some(4),
            resize_height: Some(4),
            fit_mode: ResizeFitMode::FitPad,
            anchor: Anchor9::Center,
            pad_fill: PadFill::Solid([10, 20, 30, 255]),
            filter: ResampleFilter::Nearest,
            ..Default::default()
        };
        assert_eq!(compute_output_dimensions(4, 2, &pipe), (4, 4));
        let (ow, oh, out) = apply_quick_edit_rgba(4, 2, rgba, &pipe)?;
        assert_eq!((ow, oh), (4, 4));
        // Top row (y=0) is padding; middle row (y=1) is image
        assert_eq!(&out[0..4], &[10, 20, 30, 255]);
        assert_eq!(&out[(4 * 4)..(4 * 4 + 4)], &[200, 100, 50, 255]);
        Ok(())
    }

    #[test]
    fn add_pad_adds_explicit_margins() -> Result<()> {
        let rgba = [255, 0, 0, 255].repeat(2 * 2);
        let pipe = QuickEditPipeline {
            fit_mode: ResizeFitMode::AddPad,
            pad_margins: PadMargins { top: 1, right: 2, bottom: 3, left: 4 },
            pad_fill: PadFill::Transparent,
            ..Default::default()
        };
        assert_eq!(compute_output_dimensions(2, 2, &pipe), (8, 6));
        let (ow, oh, out) = apply_quick_edit_rgba(2, 2, rgba, &pipe)?;
        assert_eq!((ow, oh), (8, 6));
        // (0,0) is transparent padding, (4,1) is red image pixel
        assert_eq!(&out[0..4], &[0, 0, 0, 0]);
        let idx = (8 + 4) * 4;
        assert_eq!(&out[idx..idx + 4], &[255, 0, 0, 255]);
        Ok(())
    }
}
