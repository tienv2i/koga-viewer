//! Pure-Rust JPEG 2000 (`.jp2`, `.j2k`, `.j2c`, `.jpx`) decoder (`L1`, zero GUI, `unsafe_code = "forbid"`).
//!
//! Backed by `hayro-jpeg2000` (`Apache-2.0 OR MIT`) with optional `target_resolution`
//! reduced-resolution decoding for thumbnails and oversized `Tier 3` overviews.

use std::fs;
use std::path::Path;

use hayro_jpeg2000::{DecodeSettings, Image as Jp2Image};
use image::{DynamicImage, RgbaImage};
use photon_image_viewer_engine_core::{EngineError, Result};

/// Decodes a JPEG 2000 file/codestream from bytes at full resolution.
pub fn decode_jp2_from_bytes(bytes: &[u8]) -> Result<DynamicImage> {
    let settings = DecodeSettings::default();
    let img =
        Jp2Image::new(bytes, &settings).map_err(|e| EngineError::Failed(format!("invalid JPEG 2000 header: {e}")))?;
    DynamicImage::from_decoder(img).map_err(|e| EngineError::Failed(format!("JPEG 2000 decode failed: {e}")))
}

/// Probes `(width, height)` from a JPEG 2000 file without decoding pixels.
pub fn probe_jp2_dimensions(path: &Path) -> Result<(u32, u32)> {
    let bytes = fs::read(path).map_err(|e| EngineError::Failed(format!("failed to read `{}`: {e}", path.display())))?;
    let img = Jp2Image::new(&bytes, &DecodeSettings::default())
        .map_err(|e| EngineError::Failed(format!("invalid JPEG 2000 header for `{}`: {e}", path.display())))?;
    Ok((img.width(), img.height()))
}

/// Decodes a JPEG 2000 file using `target_resolution` reduced-resolution hinting, returning
/// `(original_width, original_height, overview_rgba8)`.
pub fn decode_jp2_overview_from_path(path: &Path, target_max_edge: u32) -> Result<Option<(u32, u32, RgbaImage)>> {
    let cap = target_max_edge.clamp(48, 4096);
    let bytes = fs::read(path).map_err(|e| EngineError::Failed(format!("failed to read `{}`: {e}", path.display())))?;
    let full_hdr = Jp2Image::new(&bytes, &DecodeSettings::default())
        .map_err(|e| EngineError::Failed(format!("invalid JPEG 2000 header for `{}`: {e}", path.display())))?;
    let (orig_w, orig_h) = (full_hdr.width(), full_hdr.height());
    if orig_w == 0 || orig_h == 0 {
        return Ok(None);
    }
    let settings = DecodeSettings { target_resolution: Some((cap, cap)), ..DecodeSettings::default() };
    let img = Jp2Image::new(&bytes, &settings)
        .map_err(|e| EngineError::Failed(format!("invalid JPEG 2000 header for `{}`: {e}", path.display())))?;
    let decoded = DynamicImage::from_decoder(img)
        .map_err(|e| EngineError::Failed(format!("JPEG 2000 overview decode failed for `{}`: {e}", path.display())))?;
    let rgba = decoded.into_rgba8();
    if rgba.width().max(rgba.height()) <= cap {
        return Ok(Some((orig_w, orig_h, rgba)));
    }
    let scale = (cap as f32 / rgba.width() as f32).min(cap as f32 / rgba.height() as f32);
    let tw = ((rgba.width() as f32 * scale).round() as u32).max(1);
    let th = ((rgba.height() as f32 * scale).round() as u32).max(1);
    let resized = image::imageops::resize(&rgba, tw, th, image::imageops::FilterType::Triangle);
    Ok(Some((orig_w, orig_h, resized)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_JP2_8X8: &[u8] = b"\x00\x00\x00\x0cjP  \r\n\x87\n\x00\x00\x00\x14ftypjp2 \x00\x00\x00\x00jp2 \x00\x00\x00-jp2h\x00\x00\x00\x16ihdr\x00\x00\x00\x08\x00\x00\x00\x08\x00\x03\x0f\x07\x00\x00\x00\x00\x00\x0fcolr\x01\x00\x00\x00\x00\x00\x10\x00\x00\x00\xaajp2c\xffO\xffQ\x00/\x00\x00\x00\x00\x00\x08\x00\x00\x00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x08\x00\x00\x00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x03\x0f\x01\x01\x0f\x01\x01\x0f\x01\x01\xffR\x00\x0c\x00\x00\x00\x01\x01\x03\x04\x04\x00\x01\xff\\\x00\r@\x80\x88\x88\x90\x88\x88\x90\x88\x88\x90\xffd\x00%\x00\x01Created by OpenJPEG version 2.5.4\xff\x90\x00\n\x00\x00\x00\x00\x00)\x00\x01\xff\x93\xc0\x1f\x80\x08\x04\xcf\xfc0\x08\x02$\xcf\xfc0\x0c\x08\xdd?\x80\x80\x80\x80\x80\x80\x80\x80\x80\xff\xd9";

    #[test]
    fn decodes_embedded_jp2_sample_and_probes_dimensions() -> Result<()> {
        let img = decode_jp2_from_bytes(SAMPLE_JP2_8X8)?;
        assert_eq!((img.width(), img.height()), (8, 8));
        let px = img.to_rgba8().get_pixel(0, 0).0;
        assert!((i16::from(px[0]) - 0x20).abs() <= 4);
        assert!((i16::from(px[1]) - 0x80).abs() <= 4);
        assert!((i16::from(px[2]) - 0xe0).abs() <= 4);

        let dir = std::env::temp_dir().join(format!("koga_jp2_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| EngineError::Failed(e.to_string()))?;
        let path = dir.join("sample.jp2");
        fs::write(&path, SAMPLE_JP2_8X8).map_err(|e| EngineError::Failed(e.to_string()))?;
        assert_eq!(probe_jp2_dimensions(&path)?, (8, 8));
        let ov = decode_jp2_overview_from_path(&path, 64)?;
        assert!(ov.is_some());
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
