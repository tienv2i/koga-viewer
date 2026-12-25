//! Pure-Rust Apple `.icns` container decoder (`L1`, zero external dependencies).

use image::{DynamicImage, RgbaImage};
use photon_image_viewer_engine_core::{EngineError, Result};

/// Decodes the highest-resolution icon image stored inside an Apple `.icns` payload.
pub fn decode_icns_from_bytes(bytes: &[u8]) -> Result<DynamicImage> {
    if bytes.len() < 8 || &bytes[0..4] != b"icns" {
        return Err(EngineError::Failed("not an ICNS container".to_string()));
    }
    let total_len = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let limit = total_len.min(bytes.len());

    let mut png_candidates: Vec<(u32, DynamicImage)> = Vec::new();
    let mut legacy_rgb: Vec<(u32, &[u8], [u8; 4])> = Vec::new();
    let mut legacy_masks: Vec<(u32, &[u8], [u8; 4])> = Vec::new();

    let mut pos = 8usize;
    while pos + 8 <= limit {
        let tag = [bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]];
        let chunk_len = u32::from_be_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
        if chunk_len < 8 || pos + chunk_len > limit {
            break;
        }
        let payload = &bytes[pos + 8..pos + chunk_len];
        if payload.starts_with(b"\x89PNG\r\n\x1a\n")
            && let Ok(img) = image::load_from_memory(payload)
        {
            let area = img.width().saturating_mul(img.height());
            png_candidates.push((area, img));
        } else if (payload.starts_with(b"\x00\x00\x00\x0CjP  \r\n\x87\n")
            || payload.starts_with(&[0xFF, 0x4F, 0xFF, 0x51]))
            && let Ok(img) = crate::jp2::decode_jp2_from_bytes(payload)
        {
            let area = img.width().saturating_mul(img.height());
            png_candidates.push((area, img));
        } else if let Some((dim, is_mask)) = legacy_chunk_info(&tag) {
            if is_mask {
                legacy_masks.push((dim, payload, tag));
            } else {
                legacy_rgb.push((dim, payload, tag));
            }
        }
        pos += chunk_len;
    }

    if let Some((_, best)) = png_candidates.into_iter().max_by_key(|(area, _)| *area) {
        return Ok(best);
    }

    legacy_rgb.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (dim, payload, tag) in legacy_rgb {
        let mask_tag = corresponding_mask_tag(tag);
        let mask = legacy_masks.iter().find(|(d, _, t)| *d == dim && *t == mask_tag).map(|(_, m, _)| *m);
        if let Some(img) = decode_legacy_rgb_chunk(dim, payload, mask) {
            return Ok(DynamicImage::ImageRgba8(img));
        }
    }

    Err(EngineError::Failed("no supported PNG or RGB image chunks found inside ICNS file".to_string()))
}

fn legacy_chunk_info(tag: &[u8; 4]) -> Option<(u32, bool)> {
    match tag {
        b"is32" => Some((16, false)),
        b"s8mk" => Some((16, true)),
        b"il32" => Some((32, false)),
        b"l8mk" => Some((32, true)),
        b"ih32" => Some((48, false)),
        b"h8mk" => Some((48, true)),
        b"it32" => Some((128, false)),
        b"t8mk" => Some((128, true)),
        _ => None,
    }
}

const fn corresponding_mask_tag(rgb_tag: [u8; 4]) -> [u8; 4] {
    match &rgb_tag {
        b"is32" => *b"s8mk",
        b"il32" => *b"l8mk",
        b"ih32" => *b"h8mk",
        _ => *b"t8mk",
    }
}

fn decode_legacy_rgb_chunk(dim: u32, payload: &[u8], mask: Option<&[u8]>) -> Option<RgbaImage> {
    let pixel_count = (dim as usize).checked_mul(dim as usize)?;
    let expected_uncompressed = pixel_count * 3;
    let rgb_planes = if dim == 128 && payload.len() >= 4 && &payload[0..4] == b"\x00\x00\x00\x00" {
        decompress_packbits_planes(&payload[4..], pixel_count)?
    } else if payload.len() == expected_uncompressed {
        deinterleave_rgb_or_planar(payload, pixel_count)
    } else {
        decompress_packbits_planes(payload, pixel_count)?
    };
    let expected_mask_ok = mask.filter(|m| m.len() == pixel_count);
    let mut out = vec![0u8; pixel_count * 4];
    for i in 0..pixel_count {
        out[i * 4] = rgb_planes[i];
        out[i * 4 + 1] = rgb_planes[pixel_count + i];
        out[i * 4 + 2] = rgb_planes[pixel_count * 2 + i];
        out[i * 4 + 3] = expected_mask_ok.map_or(255, |m| m[i]);
    }
    RgbaImage::from_raw(dim, dim, out)
}

fn deinterleave_rgb_or_planar(raw: &[u8], pixel_count: usize) -> Vec<u8> {
    raw[..pixel_count * 3].to_vec()
}

fn decompress_packbits_planes(src: &[u8], pixel_count: usize) -> Option<Vec<u8>> {
    let target = pixel_count * 3;
    let mut out = Vec::with_capacity(target);
    let mut i = 0usize;
    while i < src.len() && out.len() < target {
        let b = src[i];
        i += 1;
        if b < 128 {
            let count = b as usize + 1;
            if i + count > src.len() {
                return None;
            }
            out.extend_from_slice(&src[i..i + count]);
            i += count;
        } else {
            let count = b as usize - 125;
            if i >= src.len() {
                return None;
            }
            let val = src[i];
            i += 1;
            let take = count.min(target - out.len());
            out.resize(out.len() + take, val);
        }
    }
    (out.len() == target).then_some(out)
}
