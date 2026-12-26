//! Fast header-only image dimension probing (`ispe`/`irot` ISOBMFF, JP2, EXIF) and
//! target-edge page decoding for Dual View (Manga) and Infinite Scroll (Manhwa) (`L1`, zero GUI).

use std::fs::File;
use std::io::Read;
use std::path::Path;

use image::imageops;
use photon_image_viewer_engine_core::{EngineError, Result};

use crate::decode::{decode_dynamic_image_with_mime, decode_via_ffmpeg_pam};
use crate::exif::{apply_exif_orientation, read_exif_orientation};
use crate::jp2::{decode_jp2_overview_from_path, probe_jp2_dimensions};
use crate::mime::detect_mime_type;
use crate::stream::stream_file_overview;

const PROBE_PREFIX_BYTES: usize = 64 * 1024;

/// Reads `(display_width, display_height)` from file headers without decoding pixels.
///
/// Supports pure-Rust ISOBMFF (`ispe`/`irot` boxes for AVIF & HEIC/HEIF), JPEG 2000
/// (`probe_jp2_dimensions`), and standard `image` formats with EXIF orientation adjustment.
pub fn probe_fast_dimensions(path: &Path) -> Result<(u32, u32)> {
    let mut file =
        File::open(path).map_err(|e| EngineError::Failed(format!("failed to open `{}`: {e}", path.display())))?;
    let mut prefix = vec![0u8; PROBE_PREFIX_BYTES];
    let n =
        file.read(&mut prefix).map_err(|e| EngineError::Failed(format!("failed to read `{}`: {e}", path.display())))?;
    prefix.truncate(n);

    let Some(mime) = detect_mime_type(path, &prefix) else {
        return Err(EngineError::Failed(format!("unsupported image format `{}`", path.display())));
    };

    if matches!(mime, "image/jp2" | "image/jpx" | "image/x-jp2-codestream") {
        return probe_jp2_dimensions(path);
    }

    if matches!(
        mime,
        "image/avif"
            | "image/avif-sequence"
            | "image/heic"
            | "image/heic-sequence"
            | "image/heif"
            | "image/heif-sequence"
    ) && let Some(dims) = parse_isobmff_dimensions(&prefix)
    {
        return Ok(dims);
    }

    let (w, h) = image::image_dimensions(path)
        .map_err(|e| EngineError::Failed(format!("failed to probe dimensions for `{}`: {e}", path.display())))?;
    let orient = if matches!(mime, "image/jpeg" | "image/tiff" | "image/webp" | "image/png") {
        read_exif_orientation(path)
    } else {
        1
    };
    if (5..=8).contains(&orient) { Ok((h, w)) } else { Ok((w, h)) }
}

/// Parses `(width, height)` from ISOBMFF `ispe` and `irot` boxes inside `meta -> iprp -> ipco`.
///
/// Works on both AVIF and HEIC/HEIF headers in microseconds without spawning `ffmpeg` or `dav1d`.
pub fn parse_isobmff_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut largest: Option<(u32, u32)> = None;
    let mut rotated_90 = false;
    scan_isobmff_boxes(bytes, 0, &mut largest, &mut rotated_90);
    let (w, h) = largest?;
    if w == 0 || h == 0 {
        return None;
    }
    if rotated_90 { Some((h, w)) } else { Some((w, h)) }
}

fn scan_isobmff_boxes(data: &[u8], depth: u8, largest: &mut Option<(u32, u32)>, rotated_90: &mut bool) {
    if depth > 6 {
        return;
    }
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let size32 = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let box_type = &data[pos + 4..pos + 8];
        let (hdr_len, box_len) = if size32 == 1 {
            if pos + 16 > data.len() {
                break;
            }
            let size64 = u64::from_be_bytes([
                data[pos + 8],
                data[pos + 9],
                data[pos + 10],
                data[pos + 11],
                data[pos + 12],
                data[pos + 13],
                data[pos + 14],
                data[pos + 15],
            ]) as usize;
            (16usize, size64)
        } else if size32 == 0 {
            (8usize, data.len() - pos)
        } else {
            (8usize, size32)
        };
        if box_len < hdr_len {
            break;
        }
        let end = pos.saturating_add(box_len).min(data.len());
        let payload = &data[pos + hdr_len..end];

        match box_type {
            b"ispe" if payload.len() >= 12 => {
                // FullBox: 4 bytes version/flags, 4 bytes width, 4 bytes height.
                let w = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
                let h = u32::from_be_bytes([payload[8], payload[9], payload[10], payload[11]]);
                let area = u64::from(w).saturating_mul(u64::from(h));
                let best_area = largest.map_or(0, |(bw, bh)| u64::from(bw).saturating_mul(u64::from(bh)));
                if area > best_area {
                    *largest = Some((w, h));
                }
            }
            b"irot" if !payload.is_empty() => {
                let angle_code = payload[0] & 0x03;
                if angle_code == 1 || angle_code == 3 {
                    *rotated_90 = true;
                }
            }
            b"meta" if payload.len() > 4 => {
                // `meta` is a FullBox (4 bytes version/flags before child boxes).
                scan_isobmff_boxes(&payload[4..], depth + 1, largest, rotated_90);
            }
            b"iprp" | b"ipco" => {
                scan_isobmff_boxes(payload, depth + 1, largest, rotated_90);
            }
            _ => {}
        }
        if end <= pos {
            break;
        }
        pos = end;
    }
}

/// Decodes a page to RGBA8 bounded by `target_max_edge` for Dual / Manhwa reading modes.
///
/// Returns `(orig_width, orig_height, decoded_width, decoded_height, rgba8)` using format-native
/// reduced-resolution decoders for JP2 (`target_resolution`), HEIC (`ffmpeg` scale), and JPEG/PNG/TIFF.
pub fn decode_page_rgba8(path: &Path, target_max_edge: u32) -> Result<(u32, u32, u32, u32, Vec<u8>)> {
    let cap = target_max_edge.clamp(256, 4096);
    let mut file =
        File::open(path).map_err(|e| EngineError::Failed(format!("failed to open `{}`: {e}", path.display())))?;
    let mut hdr = [0u8; 64];
    let n =
        file.read(&mut hdr).map_err(|e| EngineError::Failed(format!("failed to read `{}`: {e}", path.display())))?;
    let mime = detect_mime_type(path, &hdr[..n])
        .ok_or_else(|| EngineError::Failed(format!("unsupported image format `{}`", path.display())))?;

    if matches!(mime, "image/jp2" | "image/jpx" | "image/x-jp2-codestream")
        && let Ok(Some((ow, oh, ov))) = decode_jp2_overview_from_path(path, cap)
    {
        let (dw, dh) = ov.dimensions();
        return Ok((ow, oh, dw, dh, ov.into_raw()));
    }

    if matches!(mime, "image/heic" | "image/heic-sequence" | "image/heif" | "image/heif-sequence") {
        let orig = probe_fast_dimensions(path).ok();
        if let Ok(dyn_img) = decode_via_ffmpeg_pam(path, Some(cap)) {
            let rgba = dyn_img.into_rgba8();
            let (dw, dh) = rgba.dimensions();
            let (ow, oh) = orig.unwrap_or((dw, dh));
            return Ok((ow, oh, dw, dh, rgba.into_raw()));
        }
    }

    let orient = if matches!(mime, "image/jpeg" | "image/tiff" | "image/webp" | "image/png") {
        read_exif_orientation(path)
    } else {
        1
    };

    if matches!(mime, "image/png" | "image/tiff" | "image/jpeg")
        && let Ok(Some((raw_w, raw_h, ov))) = stream_file_overview(path, mime, cap)
    {
        let oriented = apply_exif_orientation(image::DynamicImage::ImageRgba8(ov), orient);
        let (ow, oh) = if (5..=8).contains(&orient) { (raw_h, raw_w) } else { (raw_w, raw_h) };
        let (dw, dh) = oriented.dimensions();
        return Ok((ow, oh, dw, dh, oriented.into_raw()));
    }

    let dyn_img = decode_dynamic_image_with_mime(path, mime)?;
    let oriented = apply_exif_orientation(dyn_img, orient);
    let (ow, oh) = oriented.dimensions();
    let final_img = if ow.max(oh) > cap {
        let scale = f64::from(cap) / f64::from(ow.max(oh));
        let tw = ((f64::from(ow) * scale).round() as u32).max(1);
        let th = ((f64::from(oh) * scale).round() as u32).max(1);
        imageops::thumbnail(&oriented, tw, th)
    } else {
        oriented
    };
    let (dw, dh) = final_img.dimensions();
    Ok((ow, oh, dw, dh, final_img.into_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_box(tag: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let len = (8 + payload.len()) as u32;
        let mut out = Vec::with_capacity(len as usize);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn parses_isobmff_ispe_and_irot_dimensions() {
        let mut ispe_payload = vec![0u8; 12];
        ispe_payload[4..8].copy_from_slice(&1600u32.to_be_bytes());
        ispe_payload[8..12].copy_from_slice(&2400u32.to_be_bytes());
        let ispe = make_box(b"ispe", &ispe_payload);
        let ipco = make_box(b"ipco", &ispe);
        let iprp = make_box(b"iprp", &ipco);
        let mut meta_payload = vec![0u8; 4];
        meta_payload.extend_from_slice(&iprp);
        let meta = make_box(b"meta", &meta_payload);
        assert_eq!(parse_isobmff_dimensions(&meta), Some((1600, 2400)));

        // With 90-degree irot box, width and height swap.
        let irot = make_box(b"irot", &[1u8]);
        let mut ipco_rot_payload = ispe;
        ipco_rot_payload.extend_from_slice(&irot);
        let ipco_rot = make_box(b"ipco", &ipco_rot_payload);
        let iprp_rot = make_box(b"iprp", &ipco_rot);
        let mut meta_rot_payload = vec![0u8; 4];
        meta_rot_payload.extend_from_slice(&iprp_rot);
        let meta_rot = make_box(b"meta", &meta_rot_payload);
        assert_eq!(parse_isobmff_dimensions(&meta_rot), Some((2400, 1600)));
    }
}
