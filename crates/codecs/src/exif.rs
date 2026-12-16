//! Safe EXIF orientation (`1..=8`) and embedded IFD1 JPEG thumbnail extraction (`L1`, zero GUI).

use std::fs::File;
use std::io::Read;
use std::path::Path;

use image::imageops::{flip_horizontal, flip_vertical, rotate90, rotate180, rotate270};
use image::{DynamicImage, RgbaImage};

/// Parses EXIF orientation (`1..=8`, defaulting to `1`) from JPEG/TIFF/PNG/WebP headers.
pub fn read_exif_orientation(path: &Path) -> u8 {
    let Some(hdr) = read_exif_prefix(path, 128 * 1024) else {
        return 1;
    };
    parse_exif_orientation_bytes(&hdr)
}

/// Extracts raw embedded JPEG thumbnail bytes from EXIF IFD1 (`0x0201`/`0x0202`) when present.
pub fn extract_exif_thumbnail_bytes(path: &Path) -> Option<Vec<u8>> {
    let hdr = read_exif_prefix(path, 256 * 1024)?;
    let tiff = find_tiff_exif_slice(&hdr)?;
    parse_ifd1_thumbnail(tiff).map(|s| s.to_vec())
}

/// Applies EXIF orientation (`1..=8`) to a decoded [`DynamicImage`] returning tightly-packed RGBA8.
pub fn apply_exif_orientation(img: DynamicImage, orientation: u8) -> RgbaImage {
    let rgba = img.into_rgba8();
    apply_exif_orientation_rgba(rgba, orientation)
}

/// Applies EXIF orientation (`1..=8`) directly to an [`RgbaImage`].
pub fn apply_exif_orientation_rgba(rgba: RgbaImage, orientation: u8) -> RgbaImage {
    match orientation {
        2 => flip_horizontal(&rgba),
        3 => rotate180(&rgba),
        4 => flip_vertical(&rgba),
        5 => flip_horizontal(&rotate90(&rgba)),
        6 => rotate90(&rgba),
        7 => flip_horizontal(&rotate270(&rgba)),
        8 => rotate270(&rgba),
        _ => rgba,
    }
}

/// Parses EXIF orientation (`1..=8`) from header bytes.
pub fn parse_exif_orientation_bytes(bytes: &[u8]) -> u8 {
    let Some(tiff) = find_tiff_exif_slice(bytes) else {
        return 1;
    };
    parse_ifd0_orientation(tiff).unwrap_or(1)
}

fn read_exif_prefix(path: &Path, max_bytes: usize) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let mut buf = vec![0u8; max_bytes];
    let n = file.read(&mut buf).ok()?;
    buf.truncate(n);
    Some(buf)
}

fn find_tiff_exif_slice(bytes: &[u8]) -> Option<&[u8]> {
    if is_tiff_header(bytes) {
        return Some(bytes);
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return find_jpeg_app1_tiff(bytes);
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return find_png_exif_chunk(bytes);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return find_webp_exif_chunk(bytes);
    }
    None
}

fn is_tiff_header(b: &[u8]) -> bool {
    b.len() >= 8 && (&b[0..4] == b"II*\0" || &b[0..4] == b"MM\0*")
}

fn find_jpeg_app1_tiff(bytes: &[u8]) -> Option<&[u8]> {
    let mut i = 2usize;
    while i + 4 <= bytes.len() {
        if bytes[i] != 0xFF {
            break;
        }
        let marker = bytes[i + 1];
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
        if seg_len < 2 || i + 2 + seg_len > bytes.len() {
            break;
        }
        let payload = &bytes[i + 4..i + 2 + seg_len];
        if marker == 0xE1 && payload.starts_with(b"Exif\0\0") && is_tiff_header(&payload[6..]) {
            return Some(&payload[6..]);
        }
        i += 2 + seg_len;
    }
    None
}

fn find_png_exif_chunk(bytes: &[u8]) -> Option<&[u8]> {
    let mut i = 8usize;
    while i + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) as usize;
        let kind = &bytes[i + 4..i + 8];
        if i + 12 + len > bytes.len() {
            break;
        }
        let payload = &bytes[i + 8..i + 8 + len];
        if kind == b"eXIf" && is_tiff_header(payload) {
            return Some(payload);
        }
        if kind == b"IEND" || kind == b"IDAT" {
            break;
        }
        i += 12 + len;
    }
    None
}

fn find_webp_exif_chunk(bytes: &[u8]) -> Option<&[u8]> {
    let mut i = 12usize;
    while i + 8 <= bytes.len() {
        let fourcc = &bytes[i..i + 4];
        let size = u32::from_le_bytes([bytes[i + 4], bytes[i + 5], bytes[i + 6], bytes[i + 7]]) as usize;
        let end = i + 8 + size;
        if end > bytes.len() {
            break;
        }
        let payload = &bytes[i + 8..end];
        if fourcc == b"EXIF" {
            let sliced = payload.strip_prefix(b"Exif\0\0").unwrap_or(payload);
            if is_tiff_header(sliced) {
                return Some(sliced);
            }
        }
        i = end + (size & 1);
    }
    None
}

#[derive(Clone, Copy)]
struct TiffEndian {
    le: bool,
}

impl TiffEndian {
    fn from_header(tiff: &[u8]) -> Option<Self> {
        if tiff.len() < 8 {
            return None;
        }
        match &tiff[0..4] {
            b"II*\0" => Some(Self { le: true }),
            b"MM\0*" => Some(Self { le: false }),
            _ => None,
        }
    }

    fn u16(self, b: &[u8], off: usize) -> Option<u16> {
        let s = b.get(off..off + 2)?;
        Some(if self.le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) })
    }

    fn u32(self, b: &[u8], off: usize) -> Option<u32> {
        let s = b.get(off..off + 4)?;
        Some(if self.le {
            u32::from_le_bytes([s[0], s[1], s[2], s[3]])
        } else {
            u32::from_be_bytes([s[0], s[1], s[2], s[3]])
        })
    }
}

fn parse_ifd0_orientation(tiff: &[u8]) -> Option<u8> {
    let e = TiffEndian::from_header(tiff)?;
    let ifd0 = e.u32(tiff, 4)? as usize;
    let count = e.u16(tiff, ifd0)? as usize;
    for idx in 0..count.min(256) {
        let off = ifd0 + 2 + idx * 12;
        let tag = e.u16(tiff, off)?;
        if tag == 0x0112 {
            let val = e.u16(tiff, off + 8)?;
            if (1..=8).contains(&val) {
                return Some(val as u8);
            }
        }
    }
    None
}

fn parse_ifd1_thumbnail(tiff: &[u8]) -> Option<&[u8]> {
    let e = TiffEndian::from_header(tiff)?;
    let ifd0 = e.u32(tiff, 4)? as usize;
    let count0 = e.u16(tiff, ifd0)? as usize;
    let ifd1 = e.u32(tiff, ifd0 + 2 + count0 * 12)? as usize;
    if ifd1 == 0 {
        return None;
    }
    let count1 = e.u16(tiff, ifd1)? as usize;
    let mut thumb_off = None;
    let mut thumb_len = None;
    for idx in 0..count1.min(256) {
        let off = ifd1 + 2 + idx * 12;
        match e.u16(tiff, off)? {
            0x0201 => thumb_off = Some(e.u32(tiff, off + 8)? as usize),
            0x0202 => thumb_len = Some(e.u32(tiff, off + 8)? as usize),
            _ => {}
        }
    }
    let (start, len) = (thumb_off?, thumb_len?);
    let end = start.checked_add(len)?;
    let slice = tiff.get(start..end)?;
    slice.starts_with(&[0xFF, 0xD8]).then_some(slice)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_exif_jpeg_with_orientation_and_thumb(orient: u16, thumb_jpeg: &[u8]) -> Vec<u8> {
        let mut tiff = Vec::new();
        // Little-endian TIFF header + IFD0 at offset 8
        tiff.extend_from_slice(b"II*\0");
        tiff.extend_from_slice(&8u32.to_le_bytes());
        // IFD0: 1 entry (0x0112 Orientation), next IFD = IFD1 at offset 26
        tiff.extend_from_slice(&1u16.to_le_bytes());
        tiff.extend_from_slice(&0x0112u16.to_le_bytes());
        tiff.extend_from_slice(&3u16.to_le_bytes()); // SHORT
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&orient.to_le_bytes());
        tiff.extend_from_slice(&0u16.to_le_bytes());
        tiff.extend_from_slice(&26u32.to_le_bytes()); // IFD1 offset

        // IFD1 at offset 26: 2 entries (0x0201 offset, 0x0202 len), next IFD = 0
        let thumb_offset = (26 + 2 + 2 * 12 + 4) as u32;
        tiff.extend_from_slice(&2u16.to_le_bytes());
        tiff.extend_from_slice(&0x0201u16.to_le_bytes());
        tiff.extend_from_slice(&4u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&thumb_offset.to_le_bytes());

        tiff.extend_from_slice(&0x0202u16.to_le_bytes());
        tiff.extend_from_slice(&4u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&(thumb_jpeg.len() as u32).to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());
        tiff.extend_from_slice(thumb_jpeg);

        let seg_len = (2 + 6 + tiff.len()) as u16;
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        jpeg.extend_from_slice(&seg_len.to_be_bytes());
        jpeg.extend_from_slice(b"Exif\0\0");
        jpeg.extend_from_slice(&tiff);
        jpeg.extend_from_slice(&[0xFF, 0xD9]);
        jpeg
    }

    #[test]
    fn parses_exif_orientation_and_extracts_ifd1_thumbnail() -> Result<(), Box<dyn std::error::Error>> {
        let embedded = [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x02, 0xFF, 0xD9];
        let payload = build_exif_jpeg_with_orientation_and_thumb(6, &embedded);
        assert_eq!(parse_exif_orientation_bytes(&payload), 6);
        let tiff = find_tiff_exif_slice(&payload).ok_or("missing tiff slice")?;
        assert_eq!(parse_ifd1_thumbnail(tiff), Some(embedded.as_slice()));
        Ok(())
    }

    #[test]
    fn applies_orientation_6_cw90_rotation() {
        let mut img = RgbaImage::new(2, 1);
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        img.put_pixel(1, 0, image::Rgba([0, 255, 0, 255]));
        let rotated = apply_exif_orientation_rgba(img, 6);
        assert_eq!(rotated.dimensions(), (1, 2));
        assert_eq!(rotated.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(rotated.get_pixel(0, 1).0, [0, 255, 0, 255]);
    }
}
