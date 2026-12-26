//! Lazy-loaded ONNX OCR runtime (`Manga-OCR` & `RapidOCR`) with warm-up, on-demand model
//! downloads, and idle auto-unload (`L1`, zero GUI, `unsafe_code = "forbid"`).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use image::RgbaImage;
use image::imageops::{FilterType, resize};
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use photon_image_viewer_engine_core::{EngineError, Result};

use crate::bg_onnx::onnx_models_dir;

/// OCR engine selector shared across `codecs`, `engine-viewer`, and `ui-iced`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OcrEngine {
    #[default]
    Tesseract,
    MangaOcr,
    RapidOcr,
}

impl OcrEngine {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tesseract => "tesseract",
            Self::MangaOcr => "manga_ocr",
            Self::RapidOcr => "rapidocr",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "tesseract" => Some(Self::Tesseract),
            "manga_ocr" => Some(Self::MangaOcr),
            "rapidocr" => Some(Self::RapidOcr),
            _ => None,
        }
    }
}

/// Download metadata for one ONNX OCR asset file.
#[derive(Clone, Copy, Debug)]
pub struct OcrModelAsset {
    pub file_name: &'static str,
    pub url: &'static str,
    pub min_bytes: u64,
}

const MANGA_OCR_ASSETS: &[OcrModelAsset] = &[
    OcrModelAsset {
        file_name: "manga-ocr-encoder.onnx",
        url: "https://huggingface.co/l0wgear/manga-ocr-2025-onnx/resolve/main/encoder_model.onnx",
        min_bytes: 1_000_000,
    },
    OcrModelAsset {
        file_name: "manga-ocr-decoder.onnx",
        url: "https://huggingface.co/l0wgear/manga-ocr-2025-onnx/resolve/main/decoder_model.onnx",
        min_bytes: 1_000_000,
    },
    OcrModelAsset {
        file_name: "manga-ocr-vocab.txt",
        url: "https://huggingface.co/l0wgear/manga-ocr-2025-onnx/resolve/main/vocab.txt",
        min_bytes: 1_024,
    },
];

const RAPID_OCR_ASSETS: &[OcrModelAsset] = &[
    OcrModelAsset {
        file_name: "ch_PP-OCRv4_det_infer.onnx",
        url: "https://huggingface.co/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_det_infer.onnx",
        min_bytes: 500_000,
    },
    OcrModelAsset {
        file_name: "ch_PP-OCRv4_rec_infer.onnx",
        url: "https://huggingface.co/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_rec_infer.onnx",
        min_bytes: 500_000,
    },
    OcrModelAsset {
        file_name: "ppocr_keys_v1.txt",
        url: "https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/main/ppocr/utils/ppocr_keys_v1.txt",
        min_bytes: 1_024,
    },
];

pub fn ocr_model_assets(engine: OcrEngine) -> &'static [OcrModelAsset] {
    match engine {
        OcrEngine::Tesseract => &[],
        OcrEngine::MangaOcr => MANGA_OCR_ASSETS,
        OcrEngine::RapidOcr => RAPID_OCR_ASSETS,
    }
}

pub fn ocr_asset_path(file_name: &str) -> PathBuf {
    onnx_models_dir().join(file_name)
}

/// Returns `true` if all ONNX model files required by `engine` are downloaded locally.
pub fn is_ocr_model_downloaded(engine: OcrEngine) -> bool {
    ocr_model_assets(engine)
        .iter()
        .all(|a| fs::metadata(ocr_asset_path(a.file_name)).is_ok_and(|m| m.is_file() && m.len() >= a.min_bytes))
}

/// Downloads all missing model assets for `engine` atomically into the shared models directory.
pub fn download_ocr_models(engine: OcrEngine) -> Result<()> {
    let dir = onnx_models_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| EngineError::Failed(format!("failed to create models dir `{}`: {e}", dir.display())))?;
    for asset in ocr_model_assets(engine) {
        let dest = dir.join(asset.file_name);
        if fs::metadata(&dest).is_ok_and(|m| m.is_file() && m.len() >= asset.min_bytes) {
            continue;
        }
        let tmp = dir.join(format!(".{}.part", asset.file_name));
        let mut resp = ureq::get(asset.url)
            .call()
            .map_err(|e| EngineError::Failed(format!("failed to download `{}`: {e}", asset.file_name)))?;
        let mut reader = resp.body_mut().as_reader();
        let mut out = File::create(&tmp)
            .map_err(|e| EngineError::Failed(format!("failed to create `{}`: {e}", tmp.display())))?;
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = reader.read(&mut buf).map_err(|e| EngineError::Failed(format!("download read error: {e}")))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| EngineError::Failed(format!("download write error: {e}")))?;
        }
        out.sync_all().map_err(|e| EngineError::Failed(format!("download sync error: {e}")))?;
        drop(out);
        fs::rename(&tmp, &dest)
            .map_err(|e| EngineError::Failed(format!("failed to finalize `{}`: {e}", dest.display())))?;
    }
    Ok(())
}

/// Deletes all downloaded ONNX model assets for `engine`.
pub fn delete_ocr_models(engine: OcrEngine) -> Result<()> {
    for asset in ocr_model_assets(engine) {
        let p = ocr_asset_path(asset.file_name);
        if p.is_file() {
            fs::remove_file(&p).map_err(|e| EngineError::Failed(format!("failed to remove `{}`: {e}", p.display())))?;
        }
    }
    Ok(())
}

struct MangaOcrSessions {
    encoder: Session,
    decoder: Session,
    vocab: Vec<String>,
}

struct RapidOcrSessions {
    rec: Session,
    keys: Vec<String>,
}

struct RuntimeInner {
    env: Option<Environment>,
    manga: Option<MangaOcrSessions>,
    rapid: Option<RapidOcrSessions>,
    last_used: Option<Instant>,
}

/// Lazy-loaded ONNX OCR runtime with explicit warm-up and idle auto-unload (0 ms startup cost).
pub struct LazyOcrRuntime {
    inner: Mutex<RuntimeInner>,
}

impl Default for LazyOcrRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl LazyOcrRuntime {
    pub fn new() -> Self {
        Self { inner: Mutex::new(RuntimeInner { env: None, manga: None, rapid: None, last_used: None }) }
    }

    /// Returns `true` if `engine`'s ONNX sessions are currently loaded in memory.
    pub fn is_warmed(&self, engine: OcrEngine) -> bool {
        let Ok(guard) = self.inner.lock() else {
            return false;
        };
        match engine {
            OcrEngine::Tesseract => true,
            OcrEngine::MangaOcr => guard.manga.is_some(),
            OcrEngine::RapidOcr => guard.rapid.is_some(),
        }
    }

    /// Lazily loads and warms up the ONNX session(s) for `engine` off the UI thread.
    pub fn warm_up(&self, engine: OcrEngine) -> Result<()> {
        if engine == OcrEngine::Tesseract {
            return Ok(());
        }
        if !is_ocr_model_downloaded(engine) {
            return Err(EngineError::Failed(format!("ONNX model for `{}` is not downloaded", engine.as_str())));
        }
        let mut guard = self.inner.lock().map_err(|_| EngineError::Failed("OCR runtime lock poisoned".into()))?;
        ensure_loaded(&mut guard, engine)?;
        guard.last_used = Some(Instant::now());
        Ok(())
    }

    /// Unloads cached ONNX sessions if idle longer than `max_idle` (no-op when `max_idle` is zero).
    pub fn unload_if_idle(&self, max_idle: Duration) -> bool {
        if max_idle.is_zero() {
            return false;
        }
        let Ok(mut guard) = self.inner.lock() else {
            return false;
        };
        if let Some(last) = guard.last_used
            && last.elapsed() >= max_idle
        {
            let had_any = guard.manga.is_some() || guard.rapid.is_some();
            guard.manga = None;
            guard.rapid = None;
            guard.last_used = None;
            return had_any;
        }
        false
    }

    /// Immediately drops all cached ONNX sessions to release RAM.
    pub fn unload_all(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.manga = None;
            guard.rapid = None;
            guard.last_used = None;
        }
    }

    /// Runs ONNX recognition on a cropped `RgbaImage` using `MangaOcr` or `RapidOcr`.
    pub fn recognize_crop(&self, engine: OcrEngine, crop: &RgbaImage) -> Result<String> {
        let mut guard = self.inner.lock().map_err(|_| EngineError::Failed("OCR runtime lock poisoned".into()))?;
        ensure_loaded(&mut guard, engine)?;
        guard.last_used = Some(Instant::now());
        match engine {
            OcrEngine::MangaOcr => {
                let s = guard.manga.as_mut().ok_or_else(|| EngineError::Failed("manga_ocr not loaded".into()))?;
                run_manga_ocr_crop(s, crop)
            }
            OcrEngine::RapidOcr => {
                let s = guard.rapid.as_mut().ok_or_else(|| EngineError::Failed("rapidocr not loaded".into()))?;
                run_rapid_ocr_crop(s, crop)
            }
            OcrEngine::Tesseract => Err(EngineError::Failed("tesseract does not use ONNX runtime".into())),
        }
    }
}

fn load_ort_session(env: &Environment, path: &PathBuf) -> Result<Session> {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4));
    let mut builder = Session::builder(env)
        .map_err(|e| EngineError::Failed(format!("ort builder failed: {e}")))?
        .with_intra_threads(threads)
        .map_err(|e| EngineError::Failed(format!("ort threads failed: {e}")))?;
    builder
        .commit_from_file(path)
        .map_err(|e| EngineError::Failed(format!("failed to load ONNX `{}`: {e}", path.display())))
}

fn ensure_loaded(inner: &mut RuntimeInner, engine: OcrEngine) -> Result<()> {
    if engine != OcrEngine::Tesseract && inner.env.is_none() {
        let env = ort::init()
            .with_name("photon-image-viewer-ocr")
            .build()
            .map_err(|e| EngineError::Failed(format!("ort env init failed: {e}")))?;
        inner.env = Some(env);
    }
    let Some(env) = inner.env.as_ref() else {
        return Ok(());
    };
    match engine {
        OcrEngine::Tesseract => Ok(()),
        OcrEngine::MangaOcr => {
            if inner.manga.is_none() {
                let enc = load_ort_session(env, &ocr_asset_path("manga-ocr-encoder.onnx"))?;
                let dec = load_ort_session(env, &ocr_asset_path("manga-ocr-decoder.onnx"))?;
                let vocab_raw = fs::read_to_string(ocr_asset_path("manga-ocr-vocab.txt"))
                    .map_err(|e| EngineError::Failed(format!("failed to read manga-ocr vocab: {e}")))?;
                let vocab: Vec<String> = vocab_raw.lines().map(ToOwned::to_owned).collect();
                inner.manga = Some(MangaOcrSessions { encoder: enc, decoder: dec, vocab });
            }
            Ok(())
        }
        OcrEngine::RapidOcr => {
            if inner.rapid.is_none() {
                let rec = load_ort_session(env, &ocr_asset_path("ch_PP-OCRv4_rec_infer.onnx"))?;
                let keys_raw = fs::read_to_string(ocr_asset_path("ppocr_keys_v1.txt"))
                    .map_err(|e| EngineError::Failed(format!("failed to read rapidocr keys: {e}")))?;
                let mut keys = vec![String::new()]; // CTC blank index 0
                keys.extend(keys_raw.lines().map(ToOwned::to_owned));
                keys.push(" ".to_string());
                inner.rapid = Some(RapidOcrSessions { rec, keys });
            }
            Ok(())
        }
    }
}

fn run_manga_ocr_crop(sess: &mut MangaOcrSessions, crop: &RgbaImage) -> Result<String> {
    let resized = resize(crop, 224, 224, FilterType::Triangle);
    let mut pixel_values = vec![0.0_f32; 3 * 224 * 224];
    for y in 0..224usize {
        for x in 0..224usize {
            let p = resized.get_pixel(x as u32, y as u32).0;
            let idx = y * 224 + x;
            pixel_values[idx] = (f32::from(p[0]) / 255.0 - 0.5) / 0.5;
            pixel_values[224 * 224 + idx] = (f32::from(p[1]) / 255.0 - 0.5) / 0.5;
            pixel_values[2 * 224 * 224 + idx] = (f32::from(p[2]) / 255.0 - 0.5) / 0.5;
        }
    }
    let enc_in = Tensor::from_array(([1usize, 3, 224, 224], pixel_values))
        .map_err(|e| EngineError::Failed(format!("manga_ocr encoder input error: {e}")))?;
    let enc_out = sess
        .encoder
        .run(ort::inputs![enc_in])
        .map_err(|e| EngineError::Failed(format!("manga_ocr encoder run failed: {e}")))?;
    let (enc_shape, enc_data) = enc_out[0]
        .try_extract_tensor::<f32>()
        .map_err(|e| EngineError::Failed(format!("manga_ocr encoder extract failed: {e}")))?;
    let enc_dims: Vec<usize> = enc_shape.iter().map(|&d| d as usize).collect();
    let enc_vec = enc_data.to_vec();

    let mut token_ids: Vec<i64> = vec![2]; // [CLS]
    for _ in 0..96 {
        let ids_tensor = Tensor::from_array(([1usize, token_ids.len()], token_ids.clone()))
            .map_err(|e| EngineError::Failed(format!("manga_ocr decoder ids error: {e}")))?;
        let hid_tensor = Tensor::from_array((enc_dims.clone(), enc_vec.clone()))
            .map_err(|e| EngineError::Failed(format!("manga_ocr decoder hidden error: {e}")))?;
        let dec_out = sess
            .decoder
            .run(ort::inputs![ids_tensor, hid_tensor])
            .map_err(|e| EngineError::Failed(format!("manga_ocr decoder run failed: {e}")))?;
        let (shape, logits) = dec_out[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| EngineError::Failed(format!("manga_ocr logits extract failed: {e}")))?;
        let vocab_sz = shape.last().copied().unwrap_or(0) as usize;
        if vocab_sz == 0 || logits.len() < vocab_sz {
            break;
        }
        let last_step = &logits[logits.len() - vocab_sz..];
        let next_id = last_step.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(3, |(i, _)| i as i64);
        if next_id == 3 {
            break; // [SEP]
        }
        token_ids.push(next_id);
    }

    let mut text = String::new();
    for &id in token_ids.iter().skip(1) {
        if let Some(tok) = sess.vocab.get(id as usize)
            && !tok.starts_with('[')
        {
            text.push_str(tok.trim_start_matches("##"));
        }
    }
    Ok(text.trim().to_string())
}

fn run_rapid_ocr_crop(sess: &mut RapidOcrSessions, crop: &RgbaImage) -> Result<String> {
    let target_h = 48u32;
    let ratio = f32::from(crop.width().max(1) as u16) / f32::from(crop.height().max(1) as u16);
    let target_w = ((target_h as f32 * ratio).round() as u32).clamp(48, 640);
    let resized = resize(crop, target_w, target_h, FilterType::Triangle);
    let hw = (target_h * target_w) as usize;
    let mut input = vec![0.0_f32; 3 * hw];
    for y in 0..target_h as usize {
        for x in 0..target_w as usize {
            let p = resized.get_pixel(x as u32, y as u32).0;
            let idx = y * (target_w as usize) + x;
            // PaddleOCR rec expects BGR normalized to [-1, 1]
            input[idx] = (f32::from(p[2]) / 255.0 - 0.5) / 0.5;
            input[hw + idx] = (f32::from(p[1]) / 255.0 - 0.5) / 0.5;
            input[2 * hw + idx] = (f32::from(p[0]) / 255.0 - 0.5) / 0.5;
        }
    }
    let tensor = Tensor::from_array(([1usize, 3, target_h as usize, target_w as usize], input))
        .map_err(|e| EngineError::Failed(format!("rapidocr input error: {e}")))?;
    let outputs =
        sess.rec.run(ort::inputs![tensor]).map_err(|e| EngineError::Failed(format!("rapidocr run failed: {e}")))?;
    let (shape, probs) = outputs[0]
        .try_extract_tensor::<f32>()
        .map_err(|e| EngineError::Failed(format!("rapidocr extract failed: {e}")))?;
    if shape.len() < 3 {
        return Ok(String::new());
    }
    let steps = shape[1] as usize;
    let classes = shape[2] as usize;
    let mut out = String::new();
    let mut prev = 0usize;
    for t in 0..steps {
        let row = &probs[t * classes..(t + 1) * classes];
        let best = row.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |(i, _)| i);
        if best != 0
            && best != prev
            && let Some(ch) = sess.keys.get(best)
        {
            out.push_str(ch);
        }
        prev = best;
    }
    Ok(out.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazy_runtime_starts_unloaded_and_respects_idle_unload() {
        let rt = LazyOcrRuntime::new();
        assert!(rt.is_warmed(OcrEngine::Tesseract));
        assert!(!rt.is_warmed(OcrEngine::MangaOcr));
        assert!(!rt.is_warmed(OcrEngine::RapidOcr));
        assert!(!rt.unload_if_idle(Duration::from_secs(0)));
        assert!(!rt.unload_if_idle(Duration::from_secs(120)));
    }
}
