//! Image MIME detection from file magic bytes and path extension (`L1`, zero GUI).

use std::path::Path;

use image::ImageFormat;

/// Supported image MIME types for opening files and desktop MIME registration.
pub const SUPPORTED_IMAGE_MIME_TYPES: &[&str] = &[
    "image/png",
    "image/apng",
    "image/jpeg",
    "image/webp",
    "image/gif",
    "image/bmp",
    "image/x-bmp",
    "image/x-ms-bmp",
    "image/tiff",
    "image/avif",
    "image/avif-sequence",
    "image/heic",
    "image/heic-sequence",
    "image/heif",
    "image/heif-sequence",
    "image/icns",
    "image/x-icns",
    "image/jp2",
    "image/jpx",
    "image/x-jp2-codestream",
    "image/vnd.microsoft.icon",
    "image/x-icon",
];

/// Detects an image MIME type from magic bytes first, then path extension.
pub fn detect_mime_type(path: &Path, bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"icns") {
        return Some("image/icns");
    }
    if bytes.starts_with(b"\x00\x00\x00\x0CjP  \r\n\x87\n") {
        return Some(detect_jp2_container_mime(bytes));
    }
    if bytes.starts_with(&[0xFF, 0x4F, 0xFF, 0x51]) {
        return Some("image/x-jp2-codestream");
    }
    if let Some(iso_mime) = detect_isobmff_mime(path, bytes) {
        return Some(iso_mime);
    }
    if let Ok(fmt) = image::guess_format(bytes)
        && let Some(mime) = format_to_mime(fmt)
    {
        return Some(mime);
    }
    mime_from_extension(path)
}

/// Detects an image MIME type from a file path extension (used for playlist scanning).
pub fn mime_from_extension(path: &Path) -> Option<&'static str> {
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        match ext.to_ascii_lowercase().as_str() {
            "avif" => return Some("image/avif"),
            "heic" => return Some("image/heic"),
            "heif" | "hif" => return Some("image/heif"),
            "icns" => return Some("image/icns"),
            "ico" => return Some("image/x-icon"),
            "jp2" => return Some("image/jp2"),
            "jpx" | "jpf" => return Some("image/jpx"),
            "j2k" | "j2c" | "jpc" => return Some("image/x-jp2-codestream"),
            _ => {}
        }
    }
    ImageFormat::from_path(path).ok().and_then(format_to_mime)
}

pub(crate) fn mime_to_image_format(mime: &str) -> Option<ImageFormat> {
    match mime {
        "image/png" => Some(ImageFormat::Png),
        "image/jpeg" => Some(ImageFormat::Jpeg),
        "image/webp" => Some(ImageFormat::WebP),
        "image/gif" => Some(ImageFormat::Gif),
        "image/bmp" => Some(ImageFormat::Bmp),
        "image/tiff" => Some(ImageFormat::Tiff),
        "image/x-icon" | "image/vnd.microsoft.icon" => Some(ImageFormat::Ico),
        "image/avif" | "image/avif-sequence" => Some(ImageFormat::Avif),
        _ => None,
    }
}

fn detect_isobmff_mime(path: &Path, bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 12 || &bytes[4..8] != b"ftyp" {
        return None;
    }
    let box_len = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let end = box_len.min(bytes.len());
    let major = &bytes[8..12];
    if let Some(m) = brand_to_mime(major) {
        return Some(m);
    }
    if major == b"mif1" || major == b"msf1" {
        let mut pos = 16usize;
        while pos + 4 <= end {
            if let Some(m) = brand_to_mime(&bytes[pos..pos + 4]) {
                return Some(m);
            }
            pos += 4;
        }
        return mime_from_extension(path)
            .filter(|m| matches!(*m, "image/avif" | "image/heic" | "image/heif"))
            .or(Some("image/heif"));
    }
    None
}

fn detect_jp2_container_mime(bytes: &[u8]) -> &'static str {
    // ftyp box immediately follows the 12-byte JPEG 2000 signature box.
    if bytes.len() >= 24 && &bytes[16..20] == b"ftyp" && &bytes[20..24] == b"jpx " {
        return "image/jpx";
    }
    "image/jp2"
}

fn brand_to_mime(brand: &[u8]) -> Option<&'static str> {
    match brand {
        b"avif" | b"avis" => Some("image/avif"),
        b"heic" | b"heix" | b"hevc" | b"hevx" => Some("image/heic"),
        b"heif" | b"heis" => Some("image/heif"),
        _ => None,
    }
}

const fn format_to_mime(format: ImageFormat) -> Option<&'static str> {
    match format {
        ImageFormat::Png => Some("image/png"),
        ImageFormat::Jpeg => Some("image/jpeg"),
        ImageFormat::WebP => Some("image/webp"),
        ImageFormat::Gif => Some("image/gif"),
        ImageFormat::Bmp => Some("image/bmp"),
        ImageFormat::Tiff => Some("image/tiff"),
        ImageFormat::Ico => Some("image/x-icon"),
        _ => None,
    }
}
