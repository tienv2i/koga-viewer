//! Native Rust ONNX Runtime (`ort`) background-removal inference and model manager (`L1`, zero GUI, `unsafe_code = "forbid"`).
//!
//! Downloads official `rembg` ONNX weights into `~/.config/photon-image-viewer/models/` (respecting `$XDG_CONFIG_HOME`
//! and `$PHOTON_IMAGE_VIEWER_MODELS_DIR`) and caches the active [`ort::session::Session`] in memory for fast repeated runs.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use image::imageops::{FilterType, resize};
use image::{GrayImage, RgbaImage};
use photon_image_viewer_engine_core::{EngineError, Result};
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;

use crate::bg_remove::RembgModel;

const RELEASE_BASE_URL: &str = "https://github.com/danielgatis/rembg/releases/download/v0.0.0";
const MIN_VALID_MODEL_BYTES: u64 = 1_048_576;

/// Static ONNX preprocessing and download metadata for a [`RembgModel`].
#[derive(Clone, Copy, Debug)]
pub struct OnnxModelSpec {
    pub file_name: &'static str,
    pub approx_size_mb: u16,
    pub input_size: (u32, u32),
    pub mean: [f32; 3],
    pub std: [f32; 3],
    pub apply_sigmoid: bool,
}

impl OnnxModelSpec {
    pub fn download_url(self) -> String {
        format!("{RELEASE_BASE_URL}/{}", self.file_name)
    }
}

pub const fn model_spec(model: RembgModel) -> OnnxModelSpec {
    match model {
        RembgModel::U2Net => OnnxModelSpec {
            file_name: "u2net.onnx",
            approx_size_mb: 167,
            input_size: (320, 320),
            mean: [0.485, 0.456, 0.406],
            std: [0.229, 0.224, 0.225],
            apply_sigmoid: false,
        },
        RembgModel::IsnetGeneral => OnnxModelSpec {
            file_name: "isnet-general-use.onnx",
            approx_size_mb: 170,
            input_size: (1024, 1024),
            mean: [0.5, 0.5, 0.5],
            std: [1.0, 1.0, 1.0],
            apply_sigmoid: false,
        },
        RembgModel::IsnetAnime => OnnxModelSpec {
            file_name: "isnet-anime.onnx",
            approx_size_mb: 167,
            input_size: (1024, 1024),
            mean: [0.485, 0.456, 0.406],
            std: [1.0, 1.0, 1.0],
            apply_sigmoid: false,
        },
        RembgModel::BirefnetGeneral => OnnxModelSpec {
            file_name: "BiRefNet-general-epoch_244.onnx",
            approx_size_mb: 927,
            input_size: (1024, 1024),
            mean: [0.485, 0.456, 0.406],
            std: [0.229, 0.224, 0.225],
            apply_sigmoid: true,
        },
        RembgModel::BirefnetMassive => OnnxModelSpec {
            file_name: "BiRefNet-massive-TR_DIS5K_TR_TEs-epoch_420.onnx",
            approx_size_mb: 927,
            input_size: (1024, 1024),
            mean: [0.485, 0.456, 0.406],
            std: [0.229, 0.224, 0.225],
            apply_sigmoid: true,
        },
        RembgModel::BriaRmbg => OnnxModelSpec {
            file_name: "bria-rmbg-2.0.onnx",
            approx_size_mb: 976,
            input_size: (1024, 1024),
            mean: [0.485, 0.456, 0.406],
            std: [0.229, 0.224, 0.225],
            apply_sigmoid: false,
        },
        RembgModel::U2NetHuman => OnnxModelSpec {
            file_name: "u2net_human_seg.onnx",
            approx_size_mb: 167,
            input_size: (320, 320),
            mean: [0.485, 0.456, 0.406],
            std: [0.229, 0.224, 0.225],
            apply_sigmoid: false,
        },
        RembgModel::Silueta => OnnxModelSpec {
            file_name: "silueta.onnx",
            approx_size_mb: 42,
            input_size: (320, 320),
            mean: [0.485, 0.456, 0.406],
            std: [0.229, 0.224, 0.225],
            apply_sigmoid: false,
        },
    }
}

/// Resolves the user model cache directory (`~/.config/photon-image-viewer/models`).
pub fn onnx_models_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("PHOTON_IMAGE_VIEWER_MODELS_DIR")
        && !custom.trim().is_empty()
    {
        return PathBuf::from(custom.trim());
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg.trim()).join("photon-image-viewer/models");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home.trim()).join(".config/photon-image-viewer/models");
    }
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.trim().is_empty()
    {
        return PathBuf::from(appdata.trim()).join("photon-image-viewer/models");
    }
    PathBuf::from(".config/photon-image-viewer/models")
}

/// Human-readable display path for [`onnx_models_dir`] (with `$HOME` abbreviated to `~`).
pub fn onnx_models_display_dir() -> String {
    let dir = onnx_models_dir();
    let raw = dir.to_string_lossy();
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
        && let Some(rest) = raw.strip_prefix(&home)
    {
        return format!("~{rest}");
    }
    raw.into_owned()
}

/// Full local filesystem path for a model's `.onnx` weight file.
pub fn onnx_model_path(model: RembgModel) -> PathBuf {
    onnx_models_dir().join(model_spec(model).file_name)
}

/// Returns `true` when the `.onnx` weight file for `model` exists locally and appears non-truncated.
pub fn is_onnx_model_downloaded(model: RembgModel) -> bool {
    let path = onnx_model_path(model);
    path.is_file() && fs::metadata(&path).is_ok_and(|m| m.len() >= MIN_VALID_MODEL_BYTES)
}

/// Downloads the `.onnx` weight file for `model` into [`onnx_models_dir`] atomically via a `.part` temp file.
pub fn download_onnx_model(model: RembgModel) -> Result<PathBuf> {
    let spec = model_spec(model);
    let dir = onnx_models_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| EngineError::Failed(format!("failed to create models directory `{}`: {e}", dir.display())))?;
    let final_path = dir.join(spec.file_name);
    if is_onnx_model_downloaded(model) {
        return Ok(final_path);
    }
    let part_path = dir.join(format!("{}.part", spec.file_name));
    let url = spec.download_url();
    let res = stream_download_to_file(&url, &part_path);
    if let Err(err) = res {
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }
    fs::rename(&part_path, &final_path).map_err(|e| {
        let _ = fs::remove_file(&part_path);
        EngineError::Failed(format!("failed finalizing model `{}`: {e}", final_path.display()))
    })?;
    Ok(final_path)
}

fn stream_download_to_file(url: &str, dest: &PathBuf) -> Result<()> {
    let mut resp = ureq::get(url)
        .call()
        .map_err(|e| EngineError::Failed(format!("failed downloading model from `{url}`: {e}")))?;
    let mut reader = resp.body_mut().as_reader();
    let mut file =
        File::create(dest).map_err(|e| EngineError::Failed(format!("failed creating `{}`: {e}", dest.display())))?;
    let mut buf = [0u8; 65_536];
    let mut total: u64 = 0;
    loop {
        let n = reader.read(&mut buf).map_err(|e| EngineError::Failed(format!("download read error: {e}")))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| EngineError::Failed(format!("download write error: {e}")))?;
        total = total.saturating_add(n as u64);
    }
    file.flush().map_err(|e| EngineError::Failed(format!("download flush error: {e}")))?;
    if total < MIN_VALID_MODEL_BYTES {
        return Err(EngineError::Failed(format!("downloaded model file is unexpectedly small ({total} bytes)")));
    }
    Ok(())
}

struct CachedMask {
    model: RembgModel,
    width: u32,
    height: u32,
    rgba_hash: u64,
    mask: Vec<f32>,
}

struct OnnxRuntimeCache {
    env: Option<Environment>,
    active: Option<(RembgModel, Session)>,
    last_mask: Option<CachedMask>,
}

/// Removes a downloaded `.onnx` model from [`onnx_models_dir`] and evicts it from the in-memory session cache.
pub fn delete_onnx_model(model: RembgModel) -> Result<()> {
    if let Ok(mut guard) = session_cache().lock() {
        if guard.active.as_ref().is_some_and(|(cached, _)| *cached == model) {
            guard.active = None;
        }
        if guard.last_mask.as_ref().is_some_and(|m| m.model == model) {
            guard.last_mask = None;
        }
    }
    let path = onnx_model_path(model);
    if path.exists() {
        fs::remove_file(&path)
            .map_err(|e| EngineError::Failed(format!("failed deleting model `{}`: {e}", path.display())))?;
    }
    Ok(())
}

fn session_cache() -> &'static Mutex<OnnxRuntimeCache> {
    static CACHE: OnceLock<Mutex<OnnxRuntimeCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(OnnxRuntimeCache { env: None, active: None, last_mask: None }))
}

fn hash_rgba_bytes(rgba: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for chunk in rgba.chunks(64) {
        for &b in chunk {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h ^ (rgba.len() as u64)
}

fn build_session(env: &Environment, model: RembgModel) -> Result<Session> {
    let path = onnx_model_path(model);
    if !is_onnx_model_downloaded(model) {
        return Err(EngineError::Failed(format!(
            "ONNX model `{}` is not downloaded yet (expected at `{}`)",
            model.as_cli_name(),
            path.display()
        )));
    }
    let threads = std::thread::available_parallelism().map(usize::from).unwrap_or(4).clamp(1, 8);
    let mut builder = Session::builder(env)
        .map_err(|e| EngineError::Failed(format!("failed initializing ONNX Runtime session builder: {e}")))?
        .with_intra_threads(threads)
        .map_err(|e| EngineError::Failed(format!("failed configuring ONNX Runtime threads: {e}")))?;
    builder
        .commit_from_file(&path)
        .map_err(|e| EngineError::Failed(format!("failed loading ONNX model `{}`: {e}", path.display())))
}

/// Runs native ONNX Runtime segmentation on RGBA8 input and returns a normalized `[0.0..=1.0]` foreground mask.
pub fn run_onnx_mask(width: u32, height: u32, rgba: &[u8], model: RembgModel) -> Result<Vec<f32>> {
    let rgba_hash = hash_rgba_bytes(rgba);
    if let Ok(guard) = session_cache().lock()
        && let Some(cached) = &guard.last_mask
        && cached.model == model
        && cached.width == width
        && cached.height == height
        && cached.rgba_hash == rgba_hash
    {
        return Ok(cached.mask.clone());
    }

    let spec = model_spec(model);
    let (in_w, in_h) = spec.input_size;
    let nchw = prepare_nchw_input(width, height, rgba, spec)?;
    let input_tensor = Tensor::from_array(([1usize, 3, in_h as usize, in_w as usize], nchw))
        .map_err(|e| EngineError::Failed(format!("failed creating ONNX input tensor: {e}")))?;

    let mut guard =
        session_cache().lock().map_err(|_| EngineError::Failed("ONNX session cache lock poisoned".to_string()))?;
    if guard.env.is_none() {
        let env = ort::init()
            .with_name("photon-image-viewer")
            .build()
            .map_err(|e| EngineError::Failed(format!("failed initializing ONNX Runtime environment: {e}")))?;
        guard.env = Some(env);
    }
    let needs_load = guard.active.as_ref().is_none_or(|(cached, _)| *cached != model);
    if needs_load {
        guard.active = None;
        let Some(env) = guard.env.as_ref() else {
            return Err(EngineError::Failed("ONNX Runtime environment unavailable".to_string()));
        };
        let session = build_session(env, model)?;
        guard.active = Some((model, session));
    }
    let mask = {
        let Some((_, session)) = guard.active.as_mut() else {
            return Err(EngineError::Failed("ONNX session unavailable".to_string()));
        };
        let input_name = session
            .inputs()
            .first()
            .map(|i| i.name().to_string())
            .ok_or_else(|| EngineError::Failed("ONNX model has no inputs".to_string()))?;
        let outputs = session
            .run(ort::inputs![input_name => input_tensor])
            .map_err(|e| EngineError::Failed(format!("ONNX inference failed: {e}")))?;
        let first_out = outputs
            .iter()
            .next()
            .map(|(_, v)| v)
            .ok_or_else(|| EngineError::Failed("ONNX model produced no outputs".to_string()))?;
        let (shape, data) = first_out
            .try_extract_tensor::<f32>()
            .map_err(|e| EngineError::Failed(format!("failed reading ONNX f32 output tensor: {e}")))?;
        let dims: Vec<usize> = shape.iter().map(|&d| d.max(0) as usize).collect();
        extract_mask_from_tensor(&dims, data, width, height, spec.apply_sigmoid)?
    };
    guard.last_mask = Some(CachedMask { model, width, height, rgba_hash, mask: mask.clone() });
    Ok(mask)
}

fn prepare_nchw_input(width: u32, height: u32, rgba: &[u8], spec: OnnxModelSpec) -> Result<Vec<f32>> {
    let img = RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| EngineError::Failed("invalid image buffer".to_string()))?;
    let (in_w, in_h) = spec.input_size;
    let resized = resize(&img, in_w, in_h, FilterType::Lanczos3);
    let raw = resized.as_raw();
    let max_px = raw.as_chunks::<4>().0.iter().flat_map(|px| [px[0], px[1], px[2]]).max().unwrap_or(0);
    let scale = f32::from(max_px).max(1e-6);

    let mut luts = [[0.0f32; 256]; 3];
    for (c, lut) in luts.iter_mut().enumerate() {
        for (v, slot) in lut.iter_mut().enumerate() {
            *slot = (v as f32 / scale - spec.mean[c]) / spec.std[c];
        }
    }

    let plane = (in_w as usize) * (in_h as usize);
    let mut nchw = vec![0.0f32; plane * 3];
    for (idx, px) in raw.as_chunks::<4>().0.iter().enumerate() {
        nchw[idx] = luts[0][usize::from(px[0])];
        nchw[plane + idx] = luts[1][usize::from(px[1])];
        nchw[2 * plane + idx] = luts[2][usize::from(px[2])];
    }
    Ok(nchw)
}

fn extract_mask_from_tensor(
    dims: &[usize],
    data: &[f32],
    orig_w: u32,
    orig_h: u32,
    apply_sigmoid: bool,
) -> Result<Vec<f32>> {
    if dims.len() < 2 {
        return Err(EngineError::Failed(format!("unexpected ONNX output rank: {dims:?}")));
    }
    let out_h = dims[dims.len() - 2];
    let out_w = dims[dims.len() - 1];
    let plane = out_h.saturating_mul(out_w);
    if plane == 0 || data.len() < plane {
        return Err(EngineError::Failed(format!("invalid ONNX output shape {dims:?} for {} elements", data.len())));
    }

    let mut pred = Vec::with_capacity(plane);
    let mut min_v = f32::INFINITY;
    let mut max_v = f32::NEG_INFINITY;
    for &raw_v in &data[..plane] {
        let v = if apply_sigmoid { 1.0 / (1.0 + (-raw_v).exp()) } else { raw_v };
        if v < min_v {
            min_v = v;
        }
        if v > max_v {
            max_v = v;
        }
        pred.push(v);
    }

    let span = (max_v - min_v).max(1e-6);
    let mask_u8: Vec<u8> =
        pred.into_iter().map(|v| (((v - min_v) / span).clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    let mask_img = GrayImage::from_raw(out_w as u32, out_h as u32, mask_u8)
        .ok_or_else(|| EngineError::Failed("failed constructing ONNX grayscale mask".to_string()))?;
    let resized = resize(&mask_img, orig_w, orig_h, FilterType::Lanczos3);
    Ok(resized.into_raw().into_iter().map(|v| f32::from(v) / 255.0).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_models_have_valid_specs_and_urls() {
        for &m in RembgModel::ALL {
            let spec = model_spec(m);
            assert!(spec.file_name.ends_with(".onnx"));
            assert!(spec.approx_size_mb > 0);
            assert!(spec.input_size.0 >= 320 && spec.input_size.1 >= 320);
            assert!(spec.download_url().starts_with("https://github.com/danielgatis/rembg/releases/download/v0.0.0/"));
        }
    }

    #[test]
    fn extract_mask_normalizes_and_resizes_correctly() -> Result<()> {
        let raw = vec![-2.0f32, 0.0, 0.0, 2.0];
        let mask = extract_mask_from_tensor(&[1, 1, 2, 2], &raw, 4, 4, true)?;
        assert_eq!(mask.len(), 16);
        assert!(mask[0] < 0.2);
        assert!(mask[15] > 0.8);
        Ok(())
    }

    #[test]
    fn onnx_model_path_lives_inside_models_dir() {
        let p = onnx_model_path(RembgModel::IsnetAnime);
        assert_eq!(p.file_name().and_then(|n| n.to_str()), Some("isnet-anime.onnx"));
        assert_eq!(p.parent(), Some(onnx_models_dir().as_path()));
    }
}
