//! Native Rust LaMa ONNX (`ort`) AI inpainting for Watermark Remover (`L1`, zero GUI, `unsafe_code = "forbid"`).
//!
//! Downloads `lama_fp32.onnx` (~198 MB) into `~/.config/photon-image-viewer/models/` (shared with Background Remover)
//! and caches the active [`ort::session::Session`] in memory. Uses context-cropped `512×512` inference
//! so even small watermarks on 4K images are reconstructed at full local sharpness.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use image::imageops::{FilterType, resize};
use image::{GrayImage, RgbaImage};
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use photon_image_viewer_engine_core::{EngineError, Result};

use crate::bg_onnx::onnx_models_dir;
use crate::edit::{EditCropRect, clamp_crop_rect};
use crate::watermark_remove::{WatermarkRegion, WatermarkShape};

pub const LAMA_MODEL_FILE: &str = "lama_fp32.onnx";
pub const LAMA_APPROX_SIZE_MB: u16 = 198;
const LAMA_DOWNLOAD_URL: &str = "https://huggingface.co/Carve/LaMa-ONNX/resolve/main/lama_fp32.onnx";
const LAMA_INPUT_SIZE: u32 = 512;
const MIN_VALID_LAMA_BYTES: u64 = 10_485_760;

/// Full local filesystem path for `lama_fp32.onnx` inside [`onnx_models_dir`].
pub fn lama_model_path() -> PathBuf {
    onnx_models_dir().join(LAMA_MODEL_FILE)
}

/// Returns `true` when `lama_fp32.onnx` exists locally and appears non-truncated.
pub fn is_lama_model_downloaded() -> bool {
    let path = lama_model_path();
    path.is_file() && fs::metadata(&path).is_ok_and(|m| m.len() >= MIN_VALID_LAMA_BYTES)
}

/// Downloads `lama_fp32.onnx` atomically into [`onnx_models_dir`] via a `.part` temp file.
pub fn download_lama_model() -> Result<PathBuf> {
    let dir = onnx_models_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| EngineError::Failed(format!("failed to create models directory `{}`: {e}", dir.display())))?;
    let final_path = dir.join(LAMA_MODEL_FILE);
    if is_lama_model_downloaded() {
        return Ok(final_path);
    }
    let part_path = dir.join(format!("{LAMA_MODEL_FILE}.part"));
    if let Err(err) = stream_download(&part_path) {
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }
    fs::rename(&part_path, &final_path).map_err(|e| {
        let _ = fs::remove_file(&part_path);
        EngineError::Failed(format!("failed finalizing LaMa model `{}`: {e}", final_path.display()))
    })?;
    Ok(final_path)
}

fn stream_download(dest: &PathBuf) -> Result<()> {
    let mut resp = ureq::get(LAMA_DOWNLOAD_URL)
        .call()
        .map_err(|e| EngineError::Failed(format!("failed downloading LaMa model: {e}")))?;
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
    if total < MIN_VALID_LAMA_BYTES {
        return Err(EngineError::Failed(format!("downloaded LaMa model is unexpectedly small ({total} bytes)")));
    }
    Ok(())
}

/// Removes `lama_fp32.onnx` from disk and evicts the cached ONNX session.
pub fn delete_lama_model() -> Result<()> {
    if let Ok(mut guard) = lama_cache().lock() {
        guard.session = None;
    }
    let path = lama_model_path();
    if path.exists() {
        fs::remove_file(&path)
            .map_err(|e| EngineError::Failed(format!("failed deleting LaMa model `{}`: {e}", path.display())))?;
    }
    Ok(())
}

struct LamaCache {
    env: Option<Environment>,
    session: Option<Session>,
}

fn lama_cache() -> &'static Mutex<LamaCache> {
    static CACHE: OnceLock<Mutex<LamaCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(LamaCache { env: None, session: None }))
}

/// Runs LaMa ONNX inpainting on a context-cropped neighborhood around `region` and composites with `feather_px`.
pub fn inpaint_region_lama(
    width: u32,
    height: u32,
    rgba: &mut [u8],
    region: WatermarkRegion,
    feather_px: u8,
    strength_pct: u8,
) -> Result<()> {
    let roi = clamp_crop_rect(
        EditCropRect { x: region.x, y: region.y, width: region.width, height: region.height },
        width,
        height,
    );
    // Context square ~3.2x the region size (at least 256px) so LaMa has rich surrounding texture.
    let ctx_side = (roi.width.max(roi.height).saturating_mul(3) + 64).clamp(256, width.max(height).min(1024));
    let cx = roi.x + roi.width / 2;
    let cy = roi.y + roi.height / 2;
    let cw = ctx_side.min(width);
    let ch = ctx_side.min(height);
    let x0 = cx.saturating_sub(cw / 2).min(width.saturating_sub(cw));
    let y0 = cy.saturating_sub(ch / 2).min(height.saturating_sub(ch));

    // Extract context RGBA crop + binary mask crop (dilated by 3px for clean borders).
    let mut crop_rgba = vec![0u8; (cw as usize) * (ch as usize) * 4];
    let mut crop_mask = vec![0u8; (cw as usize) * (ch as usize)];
    let rx0 = (roi.x - x0) as f32;
    let ry0 = (roi.y - y0) as f32;
    let rw = roi.width.max(1) as f32;
    let rh = roi.height.max(1) as f32;
    let rcx = rx0 + rw * 0.5;
    let rcy = ry0 + rh * 0.5;

    for ly in 0..(ch as usize) {
        let gy = y0 as usize + ly;
        for lx in 0..(cw as usize) {
            let gx = x0 as usize + lx;
            let src_i = (gy * width as usize + gx) * 4;
            let dst_i = (ly * cw as usize + lx) * 4;
            crop_rgba[dst_i..dst_i + 4].copy_from_slice(&rgba[src_i..src_i + 4]);
            let inside = match region.shape {
                WatermarkShape::Rectangle => {
                    let x = lx as f32 + 0.5;
                    let y = ly as f32 + 0.5;
                    x >= rx0 - 2.0 && x <= rx0 + rw + 2.0 && y >= ry0 - 2.0 && y <= ry0 + rh + 2.0
                }
                WatermarkShape::Ellipse => {
                    let nx = (lx as f32 + 0.5 - rcx) / (rw * 0.5 + 2.0).max(1.0);
                    let ny = (ly as f32 + 0.5 - rcy) / (rh * 0.5 + 2.0).max(1.0);
                    nx * nx + ny * ny <= 1.0
                }
            };
            if inside {
                crop_mask[ly * cw as usize + lx] = 255;
            }
        }
    }

    let inpainted_crop = run_lama_512(cw, ch, &crop_rgba, &crop_mask)?;

    // Composite only the feathered region back into the original image.
    let feather = f32::from(feather_px.min(24)).max(1.0);
    let strength = f32::from(strength_pct.min(100)) / 100.0;
    for ly in 0..(ch as usize) {
        let gy = y0 as usize + ly;
        for lx in 0..(cw as usize) {
            let x = lx as f32 + 0.5;
            let y = ly as f32 + 0.5;
            let geom = match region.shape {
                WatermarkShape::Rectangle => {
                    let dx = (x - rx0).min(rx0 + rw - x);
                    let dy = (y - ry0).min(ry0 + rh - y);
                    let d = dx.min(dy);
                    if d <= 0.0 { 0.0 } else { (d / feather).clamp(0.0, 1.0) }
                }
                WatermarkShape::Ellipse => {
                    let nx = (x - rcx) / (rw * 0.5).max(1.0);
                    let ny = (y - rcy) / (rh * 0.5).max(1.0);
                    let d = (nx * nx + ny * ny).sqrt();
                    let band = (feather / (rw.min(rh) * 0.5).max(1.0)).clamp(0.05, 0.5);
                    if d >= 1.0 { 0.0 } else { ((1.0 - d) / band).clamp(0.0, 1.0) }
                }
            };
            let alpha = (geom * strength).clamp(0.0, 1.0);
            if alpha <= 0.001 {
                continue;
            }
            let gx = x0 as usize + lx;
            let dst_i = (gy * width as usize + gx) * 4;
            let src_i = (ly * cw as usize + lx) * 4;
            for c in 0..3 {
                let v = f32::from(rgba[dst_i + c]) * (1.0 - alpha) + f32::from(inpainted_crop[src_i + c]) * alpha;
                rgba[dst_i + c] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Ok(())
}

fn run_lama_512(cw: u32, ch: u32, crop_rgba: &[u8], crop_mask: &[u8]) -> Result<Vec<u8>> {
    let path = lama_model_path();
    if !is_lama_model_downloaded() {
        return Err(EngineError::Failed(format!(
            "LaMa AI model is not downloaded yet (expected at `{}`)",
            path.display()
        )));
    }

    let img = RgbaImage::from_raw(cw, ch, crop_rgba.to_vec())
        .ok_or_else(|| EngineError::Failed("invalid LaMa crop buffer".to_string()))?;
    let mask_img = GrayImage::from_raw(cw, ch, crop_mask.to_vec())
        .ok_or_else(|| EngineError::Failed("invalid LaMa mask buffer".to_string()))?;
    let img_512 = resize(&img, LAMA_INPUT_SIZE, LAMA_INPUT_SIZE, FilterType::Lanczos3);
    let mask_512 = resize(&mask_img, LAMA_INPUT_SIZE, LAMA_INPUT_SIZE, FilterType::Nearest);

    let plane = (LAMA_INPUT_SIZE as usize) * (LAMA_INPUT_SIZE as usize);
    let mut img_nchw = vec![0.0f32; plane * 3];
    for (idx, px) in img_512.as_raw().as_chunks::<4>().0.iter().enumerate() {
        img_nchw[idx] = f32::from(px[0]) / 255.0;
        img_nchw[plane + idx] = f32::from(px[1]) / 255.0;
        img_nchw[2 * plane + idx] = f32::from(px[2]) / 255.0;
    }
    let mask_nchw: Vec<f32> = mask_512.as_raw().iter().map(|&v| if v >= 128 { 1.0 } else { 0.0 }).collect();

    let sz = LAMA_INPUT_SIZE as usize;
    let img_tensor = Tensor::from_array(([1usize, 3, sz, sz], img_nchw))
        .map_err(|e| EngineError::Failed(format!("failed creating LaMa image tensor: {e}")))?;
    let mask_tensor = Tensor::from_array(([1usize, 1, sz, sz], mask_nchw))
        .map_err(|e| EngineError::Failed(format!("failed creating LaMa mask tensor: {e}")))?;

    let mut guard =
        lama_cache().lock().map_err(|_| EngineError::Failed("LaMa session cache lock poisoned".to_string()))?;
    if guard.env.is_none() {
        let env = ort::init()
            .with_name("photon-image-viewer")
            .build()
            .map_err(|e| EngineError::Failed(format!("failed initializing ONNX Runtime environment: {e}")))?;
        guard.env = Some(env);
    }
    if guard.session.is_none() {
        let Some(env) = guard.env.as_ref() else {
            return Err(EngineError::Failed("ONNX Runtime environment unavailable".to_string()));
        };
        let threads = std::thread::available_parallelism().map(usize::from).unwrap_or(4).clamp(1, 8);
        let mut builder = Session::builder(env)
            .map_err(|e| EngineError::Failed(format!("failed creating LaMa session builder: {e}")))?
            .with_intra_threads(threads)
            .map_err(|e| EngineError::Failed(format!("failed configuring LaMa threads: {e}")))?;
        let session = builder
            .commit_from_file(&path)
            .map_err(|e| EngineError::Failed(format!("failed loading LaMa model `{}`: {e}", path.display())))?;
        guard.session = Some(session);
    }

    let out_512_rgba = {
        let Some(session) = guard.session.as_mut() else {
            return Err(EngineError::Failed("LaMa session unavailable".to_string()));
        };
        let in0 = session.inputs().first().map(|i| i.name().to_string()).unwrap_or_else(|| "image".to_string());
        let in1 = session.inputs().get(1).map(|i| i.name().to_string()).unwrap_or_else(|| "mask".to_string());
        let outputs = session
            .run(ort::inputs![in0 => img_tensor, in1 => mask_tensor])
            .map_err(|e| EngineError::Failed(format!("LaMa inference failed: {e}")))?;
        let first_out = outputs
            .iter()
            .next()
            .map(|(_, v)| v)
            .ok_or_else(|| EngineError::Failed("LaMa model produced no outputs".to_string()))?;
        let (_shape, data) = first_out
            .try_extract_tensor::<f32>()
            .map_err(|e| EngineError::Failed(format!("failed reading LaMa output tensor: {e}")))?;
        if data.len() < plane * 3 {
            return Err(EngineError::Failed(format!("unexpected LaMa output size: {}", data.len())));
        }
        let max_v = data[..(plane * 3)].iter().copied().fold(0.0f32, f32::max);
        let scale = if max_v <= 1.5 { 255.0 } else { 1.0 };
        let mut out = vec![255u8; plane * 4];
        for idx in 0..plane {
            out[idx * 4] = (data[idx] * scale).round().clamp(0.0, 255.0) as u8;
            out[idx * 4 + 1] = (data[plane + idx] * scale).round().clamp(0.0, 255.0) as u8;
            out[idx * 4 + 2] = (data[2 * plane + idx] * scale).round().clamp(0.0, 255.0) as u8;
        }
        out
    };

    let out_img = RgbaImage::from_raw(LAMA_INPUT_SIZE, LAMA_INPUT_SIZE, out_512_rgba)
        .ok_or_else(|| EngineError::Failed("failed building LaMa RGBA output".to_string()))?;
    Ok(resize(&out_img, cw, ch, FilterType::Lanczos3).into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lama_model_path_lives_inside_shared_models_dir() {
        let p = lama_model_path();
        assert_eq!(p.file_name().and_then(|n| n.to_str()), Some("lama_fp32.onnx"));
        assert_eq!(p.parent(), Some(onnx_models_dir().as_path()));
    }
}
