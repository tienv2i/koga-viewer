//! Unified OCR & Translation pipeline (`L1`, zero GUI, `unsafe_code = "forbid"`).
//!
//! Always decodes images through [`crate::decode::decode_dynamic_image_from_path`] + EXIF orientation
//! so **JP2/J2K/JPX**, **AVIF**, **HEIC/HEIF**, and all standard formats scan identically without
//! failing on non-PNG/JPEG inputs.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use image::imageops::{self, FilterType};
use image::{GrayImage, Luma, RgbaImage};
use photon_image_viewer_engine_core::{EngineError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::decode::decode_dynamic_image_from_path;
use crate::exif::{apply_exif_orientation, read_exif_orientation};
use crate::ocr_onnx::{LazyOcrRuntime, OcrEngine};

/// One recognized and optionally translated text block in natural document pixel coordinates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationBlock {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub original: String,
    pub translated: String,
}

/// Request parameters for scanning and optionally translating an image or region.
#[derive(Clone, Debug)]
pub struct OcrTranslateRequest {
    pub path: PathBuf,
    pub region: Option<[u32; 4]>,
    pub engine: OcrEngine,
    pub source_lang: String,
    pub target_lang: String,
}

/// Loads `path` through the unified multi-format codec (`JP2`, `AVIF`, `HEIC`, `PNG`, `JPEG`, ...),
/// applies EXIF orientation, and optionally crops `[x, y, w, h]`.
pub fn load_and_crop_for_ocr(path: &Path, region: Option<[u32; 4]>) -> Result<(RgbaImage, [u32; 4])> {
    let (mime, dyn_img) = decode_dynamic_image_from_path(path)?;
    let orient = if matches!(mime.as_str(), "image/jpeg" | "image/tiff" | "image/webp" | "image/png") {
        read_exif_orientation(path)
    } else {
        1
    };
    let full = apply_exif_orientation(dyn_img, orient);
    let (fw, fh) = full.dimensions();
    if fw == 0 || fh == 0 {
        return Err(EngineError::Failed("empty image".to_string()));
    }
    let Some([rx, ry, rw, rh]) = region else {
        return Ok((full, [0, 0, fw, fh]));
    };
    let x = rx.min(fw.saturating_sub(1));
    let y = ry.min(fh.saturating_sub(1));
    let w = rw.max(1).min(fw.saturating_sub(x));
    let h = rh.max(1).min(fh.saturating_sub(y));
    let cropped = imageops::crop_imm(&full, x, y, w, h).to_image();
    Ok((cropped, [x, y, w, h]))
}

/// Runs OCR (using `Tesseract`, `MangaOcr`, or `RapidOcr`) and optional Google Translate via `ureq`.
pub fn run_ocr_and_translate(runtime: &LazyOcrRuntime, req: &OcrTranslateRequest) -> Result<Vec<TranslationBlock>> {
    let (crop, [rx, ry, rw, rh]) = load_and_crop_for_ocr(&req.path, req.region)?;
    let mut blocks = match req.engine {
        OcrEngine::Tesseract => {
            if req.region.is_some() {
                let text = run_tesseract_region(&crop, &req.source_lang)?;
                if text.is_empty() {
                    Vec::new()
                } else {
                    vec![TranslationBlock { x: rx, y: ry, w: rw, h: rh, original: text, translated: String::new() }]
                }
            } else {
                run_tesseract_full_page(&crop, &req.source_lang)?
            }
        }
        OcrEngine::MangaOcr | OcrEngine::RapidOcr => {
            let text = runtime.recognize_crop(req.engine, &crop)?;
            if text.is_empty() {
                Vec::new()
            } else {
                vec![TranslationBlock { x: rx, y: ry, w: rw, h: rh, original: text, translated: String::new() }]
            }
        }
    };

    if !req.target_lang.trim().is_empty() {
        let sl = google_sl_for(&req.source_lang, req.engine);
        for block in &mut blocks {
            block.translated = google_translate_ureq(&block.original, sl, &req.target_lang)?;
        }
    }
    Ok(blocks)
}

fn google_sl_for(source_lang: &str, engine: OcrEngine) -> &'static str {
    if engine == OcrEngine::MangaOcr {
        return "ja";
    }
    match source_lang {
        "eng" => "en",
        "jpn" | "jpn_vert" => "ja",
        "chi_sim" => "zh-CN",
        "chi_tra" => "zh-TW",
        "kor" => "ko",
        "vie" => "vi",
        _ => "auto",
    }
}

/// Translates `text` via Google Translate GTX endpoint using workspace `ureq` (no `curl` subprocess).
pub fn google_translate_ureq(text: &str, sl: &str, tl: &str) -> Result<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let mut resp = ureq::get("https://translate.googleapis.com/translate_a/single")
        .query("client", "gtx")
        .query("sl", sl)
        .query("tl", tl)
        .query("dt", "t")
        .query("q", trimmed)
        .call()
        .map_err(|e| EngineError::Failed(format!("Google Translate request failed: {e}")))?;
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| EngineError::Failed(format!("Google Translate read failed: {e}")))?;
    let parsed: Value =
        serde_json::from_str(&body).map_err(|e| EngineError::Failed(format!("invalid translate JSON: {e}")))?;
    let mut out = String::new();
    if let Some(sentences) = parsed.get(0).and_then(Value::as_array) {
        for seg in sentences {
            if let Some(part) = seg.get(0).and_then(Value::as_str) {
                out.push_str(part);
            }
        }
    }
    Ok(out.trim().to_string())
}

/// Sidecar JSON file path storing saved translations alongside `image_path`.
pub fn translation_sidecar_path(image_path: &Path) -> PathBuf {
    let mut os = image_path.as_os_str().to_os_string();
    os.push(".photon-translate.json");
    PathBuf::from(os)
}

pub fn save_translation_sidecar(image_path: &Path, blocks: &[TranslationBlock]) -> Result<PathBuf> {
    let sidecar = translation_sidecar_path(image_path);
    let raw = serde_json::to_string_pretty(blocks)
        .map_err(|e| EngineError::Failed(format!("failed to serialize translations: {e}")))?;
    fs::write(&sidecar, format!("{raw}\n"))
        .map_err(|e| EngineError::Failed(format!("failed to write `{}`: {e}", sidecar.display())))?;
    Ok(sidecar)
}

pub fn load_translation_sidecar(image_path: &Path) -> Vec<TranslationBlock> {
    let sidecar = translation_sidecar_path(image_path);
    fs::read_to_string(&sidecar).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn delete_translation_sidecar(image_path: &Path) -> Result<()> {
    let sidecar = translation_sidecar_path(image_path);
    if sidecar.is_file() {
        fs::remove_file(&sidecar)
            .map_err(|e| EngineError::Failed(format!("failed to remove `{}`: {e}", sidecar.display())))?;
    }
    Ok(())
}

fn preprocess_for_tesseract(crop: &RgbaImage) -> (GrayImage, GrayImage, f32) {
    let scaled = if crop.width() < 420 || crop.height() < 140 {
        imageops::resize(crop, (crop.width() * 2).min(2400), (crop.height() * 2).min(2400), FilterType::Lanczos3)
    } else {
        crop.clone()
    };
    let gray = imageops::grayscale(&scaled);
    let mut hist = [0u32; 256];
    let mut sum = 0u64;
    for p in gray.pixels() {
        hist[usize::from(p[0])] += 1;
        sum += u64::from(p[0]);
    }
    let total = (u64::from(gray.width()) * u64::from(gray.height())).max(1);
    let mean = (sum as f64 / total as f64) as f32;
    let lo = percentile_bucket(&hist, (total as f64 * 0.02) as u64);
    let hi = percentile_bucket(&hist, (total as f64 * 0.98) as u64);
    let span = f32::from(hi.saturating_sub(lo).max(1));

    let mut normal = GrayImage::new(gray.width(), gray.height());
    let mut inverted = GrayImage::new(gray.width(), gray.height());
    for (x, y, p) in gray.enumerate_pixels() {
        let v = ((f32::from(p[0].saturating_sub(lo)) / span) * 255.0).clamp(0.0, 255.0) as u8;
        normal.put_pixel(x, y, Luma([v]));
        inverted.put_pixel(x, y, Luma([255u8.saturating_sub(v)]));
    }
    (normal, inverted, mean)
}

fn percentile_bucket(hist: &[u32; 256], target: u64) -> u8 {
    let mut acc = 0u64;
    for (i, &c) in hist.iter().enumerate() {
        acc += u64::from(c);
        if acc >= target {
            return i as u8;
        }
    }
    255
}

fn run_tesseract_region(crop: &RgbaImage, lang: &str) -> Result<String> {
    let (normal, inverted, mean) = preprocess_for_tesseract(crop);
    let (first, second) = if mean < 110.0 { (&inverted, &normal) } else { (&normal, &inverted) };
    let t1 = run_tesseract_gray(first, lang, true)?;
    if !t1.is_empty() {
        return Ok(t1);
    }
    run_tesseract_gray(second, lang, true)
}

fn run_tesseract_gray(img: &GrayImage, lang: &str, single_region: bool) -> Result<String> {
    let tmp = std::env::temp_dir().join(format!("photon_ocr_{}_{}.png", std::process::id(), img.width()));
    img.save(&tmp).map_err(|e| EngineError::Failed(format!("failed to write temp OCR PNG: {e}")))?;
    let psm = if lang == "jpn_vert" { "5" } else { "6" };
    let mut cmd = Command::new("tesseract");
    cmd.arg(&tmp).arg("stdout").arg("-l").arg(lang);
    if single_region {
        cmd.args(["--psm", psm]);
    }
    let out = cmd.output().map_err(|e| format_tesseract_spawn_error(&e));
    let _ = fs::remove_file(&tmp);
    let out = out?;
    if !out.status.success() {
        return Err(format_tesseract_stderr(&out.stderr, lang));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" "))
}

fn run_tesseract_full_page(full: &RgbaImage, lang: &str) -> Result<Vec<TranslationBlock>> {
    let tmp = std::env::temp_dir().join(format!("photon_ocr_page_{}.png", std::process::id()));
    full.save(&tmp).map_err(|e| EngineError::Failed(format!("failed to write temp OCR page: {e}")))?;
    let out = Command::new("tesseract")
        .arg(&tmp)
        .arg("stdout")
        .args(["-l", lang, "tsv"])
        .output()
        .map_err(|e| format_tesseract_spawn_error(&e));
    let _ = fs::remove_file(&tmp);
    let out = out?;
    if !out.status.success() {
        return Err(format_tesseract_stderr(&out.stderr, lang));
    }
    Ok(parse_tesseract_tsv(&String::from_utf8_lossy(&out.stdout)))
}

fn format_tesseract_spawn_error(err: &std::io::Error) -> EngineError {
    if err.kind() == std::io::ErrorKind::NotFound {
        EngineError::Failed(
            "Tesseract CLI not found. Install `tesseract` + language packs, or switch engine to RapidOCR / Manga-OCR (ONNX)."
                .to_string(),
        )
    } else {
        EngineError::Failed(format!("failed to run tesseract: {err}"))
    }
}

fn format_tesseract_stderr(stderr: &[u8], lang: &str) -> EngineError {
    let text = String::from_utf8_lossy(stderr);
    if text.contains("Error opening data file") || text.contains("Failed loading language") {
        EngineError::Failed(format!(
            "Tesseract language `{lang}` is missing. Install `tesseract-data-{lang}` or switch to RapidOCR / Manga-OCR."
        ))
    } else {
        EngineError::Failed(text.lines().last().unwrap_or("tesseract OCR failed").trim().to_string())
    }
}

struct TsvParagraph {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    words: Vec<String>,
}

fn parse_tesseract_tsv(tsv: &str) -> Vec<TranslationBlock> {
    let mut grouped: BTreeMap<(i32, i32), TsvParagraph> = BTreeMap::new();
    for line in tsv.lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }
        let text = cols[11].trim();
        let conf: f32 = cols[10].parse().unwrap_or(-1.0);
        if text.is_empty() || conf < 25.0 {
            continue;
        }
        let block_num: i32 = cols[2].parse().unwrap_or(0);
        let par_num: i32 = cols[3].parse().unwrap_or(0);
        let x: u32 = cols[6].parse().unwrap_or(0);
        let y: u32 = cols[7].parse().unwrap_or(0);
        let w: u32 = cols[8].parse().unwrap_or(0);
        let h: u32 = cols[9].parse().unwrap_or(0);
        let entry = grouped.entry((block_num, par_num)).or_insert(TsvParagraph {
            x0: x,
            y0: y,
            x1: x + w,
            y1: y + h,
            words: Vec::new(),
        });
        entry.x0 = entry.x0.min(x);
        entry.y0 = entry.y0.min(y);
        entry.x1 = entry.x1.max(x + w);
        entry.y1 = entry.y1.max(y + h);
        entry.words.push(text.to_string());
    }
    grouped
        .into_values()
        .map(|p| TranslationBlock {
            x: p.x0,
            y: p.y0,
            w: p.x1.saturating_sub(p.x0).max(4),
            h: p.y1.saturating_sub(p.y0).max(4),
            original: p.words.join(" "),
            translated: String::new(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_JP2_8X8: &[u8] = b"\x00\x00\x00\x0cjP  \r\n\x87\n\x00\x00\x00\x14ftypjp2 \x00\x00\x00\x00jp2 \x00\x00\x00-jp2h\x00\x00\x00\x16ihdr\x00\x00\x00\x08\x00\x00\x00\x08\x00\x03\x0f\x07\x00\x00\x00\x00\x00\x0fcolr\x01\x00\x00\x00\x00\x00\x10\x00\x00\x00\xaajp2c\xffO\xffQ\x00/\x00\x00\x00\x00\x00\x08\x00\x00\x00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x08\x00\x00\x00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x03\x0f\x01\x01\x0f\x01\x01\x0f\x01\x01\xffR\x00\x0c\x00\x00\x00\x01\x01\x03\x04\x04\x00\x01\xff\\\x00\r@\x80\x88\x88\x90\x88\x88\x90\x88\x88\x90\xffd\x00%\x00\x01Created by OpenJPEG version 2.5.4\xff\x90\x00\n\x00\x00\x00\x00\x00)\x00\x01\xff\x93\xc0\x1f\x80\x08\x04\xcf\xfc0\x08\x02$\xcf\xfc0\x0c\x08\xdd?\x80\x80\x80\x80\x80\x80\x80\x80\x80\xff\xd9";

    #[test]
    fn loads_and_crops_jp2_images_for_ocr_without_failing() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("photon_ocr_jp2_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| EngineError::Failed(e.to_string()))?;
        let jp2_path = dir.join("manga_page.jp2");
        fs::write(&jp2_path, SAMPLE_JP2_8X8).map_err(|e| EngineError::Failed(e.to_string()))?;

        let (crop, rect) = load_and_crop_for_ocr(&jp2_path, Some([2, 2, 4, 4]))?;
        assert_eq!(rect, [2, 2, 4, 4]);
        assert_eq!(crop.dimensions(), (4, 4));

        // Verify sidecar save/load/delete round-trip on the JP2 path.
        let blocks = vec![TranslationBlock {
            x: 2,
            y: 2,
            w: 4,
            h: 4,
            original: "こんにちは".to_string(),
            translated: "Xin chào".to_string(),
        }];
        save_translation_sidecar(&jp2_path, &blocks)?;
        assert_eq!(load_translation_sidecar(&jp2_path), blocks);
        delete_translation_sidecar(&jp2_path)?;
        assert!(load_translation_sidecar(&jp2_path).is_empty());

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
