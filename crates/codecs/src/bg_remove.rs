//! Pure-Rust Background Remover + optional local `rembg` CLI integration (`L1`, zero GUI, `unsafe_code = "forbid"`).

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use image::RgbaImage;
use image::imageops::blur;
use koga_viewer_engine_core::{EngineError, Result};

use crate::encode::encode_rgba_image;

/// Background removal engine mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BgEngineMode {
    /// Border-seeded smart matting (pure Rust, instant offline preview).
    #[default]
    SmartAuto,
    /// Removes pixels matching a user-picked key color (studio backdrop / chroma key).
    ColorKey,
    /// Invokes local `rembg` CLI (`rembg i -m <model>`) for deep-learning segmentation.
    RembgCli,
}

/// Model name passed to `rembg i -m <model>` when [`BgEngineMode::RembgCli`] is selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RembgModel {
    #[default]
    U2Net,
    IsnetGeneral,
    IsnetAnime,
    BirefnetGeneral,
    BirefnetMassive,
    BriaRmbg,
    U2NetHuman,
    Silueta,
}

impl RembgModel {
    pub const ALL: &'static [Self] = &[
        Self::U2Net,
        Self::IsnetGeneral,
        Self::IsnetAnime,
        Self::BirefnetGeneral,
        Self::BirefnetMassive,
        Self::BriaRmbg,
        Self::U2NetHuman,
        Self::Silueta,
    ];

    pub const fn as_cli_name(self) -> &'static str {
        match self {
            Self::U2Net => "u2net",
            Self::IsnetGeneral => "isnet-general-use",
            Self::IsnetAnime => "isnet-anime",
            Self::BirefnetGeneral => "birefnet-general",
            Self::BirefnetMassive => "birefnet-massive",
            Self::BriaRmbg => "bria-rmbg",
            Self::U2NetHuman => "u2net_human_seg",
            Self::Silueta => "silueta",
        }
    }
}

/// Output background replacement mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BgOutputMode {
    #[default]
    Transparent,
    SolidColor,
    BlurBackground,
}

/// Preview visualization mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BgPreviewMode {
    #[default]
    Composite,
    AlphaMask,
}

/// Parameters controlling Background Removal and output compositing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BgRemoveParams {
    pub engine: BgEngineMode,
    pub rembg_model: RembgModel,
    /// Optional Python virtual environment directory or direct `rembg` / `python` executable path.
    pub rembg_venv: Option<String>,
    /// Color distance tolerance (`1..=100`, default `28`).
    pub tolerance: u8,
    /// Alpha edge feather radius in pixels (`0..=20`, default `2`).
    pub feather_px: u8,
    /// Morphological edge shrink (`< 0`) or expand (`> 0`) in pixels (`-10..=10`).
    pub edge_shift: i8,
    /// When `true`, only background connected to image borders is removed (protects interior details).
    pub contiguous: bool,
    /// When `true`, keeps background instead of foreground.
    pub invert_mask: bool,
    /// Target color for [`BgEngineMode::ColorKey`].
    pub key_color: [u8; 4],
    pub output_mode: BgOutputMode,
    /// Replacement color for [`BgOutputMode::SolidColor`].
    pub replace_color: [u8; 4],
    /// Gaussian blur sigma for [`BgOutputMode::BlurBackground`] (`1..=30`, default `10`).
    pub blur_radius: u8,
    pub preview_mode: BgPreviewMode,
}

impl Default for BgRemoveParams {
    fn default() -> Self {
        Self {
            engine: BgEngineMode::SmartAuto,
            rembg_model: RembgModel::U2Net,
            rembg_venv: None,
            tolerance: 28,
            feather_px: 2,
            edge_shift: 0,
            contiguous: true,
            invert_mask: false,
            key_color: [255, 255, 255, 255],
            output_mode: BgOutputMode::Transparent,
            replace_color: [255, 255, 255, 255],
            blur_radius: 10,
            preview_mode: BgPreviewMode::Composite,
        }
    }
}

/// Resolved executable command for running `rembg` (from a Python `venv` or system `PATH`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RembgExecutable {
    pub program: PathBuf,
    pub prefix_args: Vec<String>,
    pub venv_dir: Option<PathBuf>,
}

impl RembgExecutable {
    /// Human-readable display path (with `$HOME` abbreviated to `~`).
    pub fn display_path(&self) -> String {
        let raw = self.program.to_string_lossy();
        if let Ok(home) = std::env::var("HOME")
            && !home.is_empty()
            && let Some(rest) = raw.strip_prefix(&home)
        {
            return format!("~{rest}");
        }
        raw.into_owned()
    }
}

fn expand_tilde(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/")
        && let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home).join(rest);
    }
    if trimmed == "~"
        && let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home);
    }
    PathBuf::from(trimmed)
}

fn resolve_from_venv_dir(dir: &Path) -> Option<RembgExecutable> {
    if !dir.is_dir() {
        return None;
    }
    for rel in ["bin/rembg", "Scripts/rembg.exe", "Scripts/rembg"] {
        let exe = dir.join(rel);
        if exe.is_file() {
            return Some(RembgExecutable { program: exe, prefix_args: Vec::new(), venv_dir: Some(dir.to_path_buf()) });
        }
    }
    for rel in ["bin/python3", "bin/python", "Scripts/python.exe", "Scripts/python"] {
        let py = dir.join(rel);
        if py.is_file() {
            return Some(RembgExecutable {
                program: py,
                prefix_args: vec!["-m".to_string(), "rembg".to_string()],
                venv_dir: Some(dir.to_path_buf()),
            });
        }
    }
    None
}

fn resolve_from_explicit_path(path: &Path) -> Option<RembgExecutable> {
    if path.is_dir() {
        return resolve_from_venv_dir(path);
    }
    if !path.is_file() {
        return None;
    }
    let venv_dir =
        path.parent().and_then(Path::parent).filter(|p| p.join("pyvenv.cfg").is_file()).map(Path::to_path_buf);
    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    let prefix_args =
        if fname.starts_with("python") { vec!["-m".to_string(), "rembg".to_string()] } else { Vec::new() };
    Some(RembgExecutable { program: path.to_path_buf(), prefix_args, venv_dir })
}

fn find_rembg_in_path() -> Option<RembgExecutable> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in ["rembg", "rembg.exe"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return resolve_from_explicit_path(&candidate);
            }
        }
    }
    None
}

fn default_venv_candidates() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for env_key in ["REMBG_VENV", "VIRTUAL_ENV"] {
        if let Ok(val) = std::env::var(env_key)
            && !val.trim().is_empty()
        {
            dirs.push(expand_tilde(&val));
        }
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
        && !xdg.trim().is_empty()
    {
        dirs.push(PathBuf::from(xdg).join("koga-viewer/venv"));
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        let h = PathBuf::from(home);
        dirs.push(h.join(".local/share/koga-viewer/venv"));
        dirs.push(h.join(".venvs/rembg"));
        dirs.push(h.join(".rembg-venv"));
        dirs.push(h.join("rembg-venv"));
    }
    dirs.push(PathBuf::from(".venv"));
    dirs.push(PathBuf::from("venv"));
    dirs
}

/// Resolves the `rembg` command from an explicit Python `venv` / binary path or auto-detected locations.
pub fn resolve_rembg_command(venv_override: Option<&str>) -> Option<RembgExecutable> {
    if let Some(raw) = venv_override.map(str::trim).filter(|s| !s.is_empty()) {
        return resolve_from_explicit_path(&expand_tilde(raw));
    }
    for dir in default_venv_candidates() {
        if let Some(exe) = resolve_from_explicit_path(&dir) {
            return Some(exe);
        }
    }
    find_rembg_in_path()
}

/// Returns `true` if `rembg` is detected in a Python `venv` or on `PATH` (fast filesystem check).
pub fn is_rembg_cli_available() -> bool {
    resolve_rembg_command(None).is_some()
}

/// Probes `rembg` availability for the given optional venv path, returning its display path when found.
pub fn probe_rembg_cli(venv_override: Option<&str>) -> Option<String> {
    resolve_rembg_command(venv_override).map(|exe| exe.display_path())
}

/// Computes foreground alpha mask `[0.0..=1.0]` (`1.0` = foreground, `0.0` = background) and
/// composites the requested output background (`Transparent`, `SolidColor`, `BlurBackground`, or `AlphaMask`).
pub fn remove_background_rgba(width: u32, height: u32, rgba: Vec<u8>, params: &BgRemoveParams) -> Result<Vec<u8>> {
    let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if rgba.len() != expected {
        return Err(EngineError::Failed("invalid image buffer dimensions".to_string()));
    }
    if width == 0 || height == 0 {
        return Ok(rgba);
    }

    let mut mask = if params.engine == BgEngineMode::RembgCli {
        run_rembg_cli_mask(width, height, &rgba, params.rembg_model, params.rembg_venv.as_deref())?
    } else {
        compute_builtin_fg_mask(width as usize, height as usize, &rgba, params)
    };

    if params.edge_shift != 0 {
        mask = morph_shift_mask(&mask, width as usize, height as usize, params.edge_shift);
    }
    if params.feather_px > 0 {
        mask = box_blur_mask(&mask, width as usize, height as usize, usize::from(params.feather_px.min(20)));
    }
    if params.invert_mask {
        for m in &mut mask {
            *m = 1.0 - *m;
        }
    }

    Ok(composite_with_mask(width, height, &rgba, &mask, params))
}

/// Runs `rembg i -m <model>` (from venv or `PATH`) on PNG-encoded input and extracts its normalized alpha mask.
fn run_rembg_cli_mask(
    width: u32,
    height: u32,
    rgba: &[u8],
    model: RembgModel,
    venv_override: Option<&str>,
) -> Result<Vec<f32>> {
    let exe = resolve_rembg_command(venv_override).ok_or_else(|| {
        EngineError::Failed(
            "rembg CLI not found (install `pip install rembg[cli]` or set a Python venv path)".to_string(),
        )
    })?;
    let img = RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| EngineError::Failed("invalid image buffer".to_string()))?;
    let png_in = encode_rgba_image(&img, "png", 100)?;
    let mut cmd = Command::new(&exe.program);
    cmd.args(&exe.prefix_args).args(["i", "-m", model.as_cli_name()]);
    if let Some(venv) = &exe.venv_dir {
        cmd.env("VIRTUAL_ENV", venv);
        let bin_dir = if venv.join("bin").is_dir() { venv.join("bin") } else { venv.join("Scripts") };
        let mut paths = vec![bin_dir];
        if let Some(existing) = std::env::var_os("PATH") {
            paths.extend(std::env::split_paths(&existing));
        }
        if let Ok(joined) = std::env::join_paths(paths) {
            cmd.env("PATH", joined);
        }
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| EngineError::Failed(format!("failed launching `{}`: {e}", exe.display_path())))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&png_in);
    }
    let output =
        child.wait_with_output().map_err(|e| EngineError::Failed(format!("failed waiting for rembg CLI: {e}")))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(EngineError::Failed(format!("rembg CLI failed: {}", err.trim())));
    }
    let decoded = image::load_from_memory(&output.stdout)
        .map_err(|e| EngineError::Failed(format!("failed decoding rembg PNG output: {e}")))?
        .to_rgba8();
    if decoded.width() != width || decoded.height() != height {
        return Err(EngineError::Failed("rembg output dimensions mismatch".to_string()));
    }
    Ok(decoded.as_raw().as_chunks::<4>().0.iter().map(|px| f32::from(px[3]) / 255.0).collect())
}

fn compute_builtin_fg_mask(w: usize, h: usize, rgba: &[u8], params: &BgRemoveParams) -> Vec<f32> {
    // Max perceptual RGB distance for background matching (~0..=441 scaled by tolerance 1..=100)
    let thresh = f32::from(params.tolerance.clamp(1, 100)) * 2.4;
    let soft_band = (thresh * 0.35).max(8.0);
    let n = w * h;

    let bg_samples: Vec<[f32; 3]> = match params.engine {
        BgEngineMode::ColorKey => {
            vec![[f32::from(params.key_color[0]), f32::from(params.key_color[1]), f32::from(params.key_color[2])]]
        }
        BgEngineMode::SmartAuto | BgEngineMode::RembgCli => sample_border_palette(w, h, rgba),
    };

    if params.contiguous {
        // Flood-fill from all 4 image borders through pixels matching the border palette or smooth local color.
        let mut bg_mask = vec![0.0f32; n];
        let mut visited = vec![false; n];
        let mut queue = VecDeque::with_capacity((w + h) * 2);

        let try_seed = |idx: usize, visited: &mut [bool], bg_mask: &mut [f32], q: &mut VecDeque<usize>| {
            let p = px_rgb(rgba, idx);
            let d = min_palette_dist(p, &bg_samples);
            if d <= thresh + soft_band {
                visited[idx] = true;
                bg_mask[idx] = ((thresh + soft_band - d) / (soft_band * 1.5)).clamp(0.0, 1.0);
                q.push_back(idx);
            }
        };

        for x in 0..w {
            try_seed(x, &mut visited, &mut bg_mask, &mut queue);
            if h > 1 {
                try_seed((h - 1) * w + x, &mut visited, &mut bg_mask, &mut queue);
            }
        }
        for y in 1..(h.saturating_sub(1)) {
            try_seed(y * w, &mut visited, &mut bg_mask, &mut queue);
            if w > 1 {
                try_seed(y * w + (w - 1), &mut visited, &mut bg_mask, &mut queue);
            }
        }

        let local_step = (thresh * 0.45).max(12.0);
        while let Some(cur) = queue.pop_front() {
            let cx = cur % w;
            let cy = cur / w;
            let cur_rgb = px_rgb(rgba, cur);
            let neighbors = [
                (cx > 0).then(|| cur - 1),
                (cx + 1 < w).then(|| cur + 1),
                (cy > 0).then(|| cur - w),
                (cy + 1 < h).then(|| cur + w),
            ];
            for nb in neighbors.into_iter().flatten() {
                if visited[nb] {
                    continue;
                }
                let nb_rgb = px_rgb(rgba, nb);
                let d_pal = min_palette_dist(nb_rgb, &bg_samples);
                let d_loc = rgb_dist(cur_rgb, nb_rgb);
                if d_pal <= thresh + soft_band && d_loc <= local_step {
                    visited[nb] = true;
                    bg_mask[nb] = ((thresh + soft_band - d_pal) / (soft_band * 1.5)).clamp(0.0, 1.0);
                    if d_pal <= thresh {
                        queue.push_back(nb);
                    }
                }
            }
        }
        bg_mask.into_iter().map(|b| 1.0 - b).collect()
    } else {
        // Global color distance matting
        let mut fg = vec![1.0f32; n];
        for (i, slot) in fg.iter_mut().enumerate() {
            let d = min_palette_dist(px_rgb(rgba, i), &bg_samples);
            if d <= thresh {
                *slot = 0.0;
            } else if d < thresh + soft_band {
                *slot = (d - thresh) / soft_band;
            }
        }
        fg
    }
}

fn sample_border_palette(w: usize, h: usize, rgba: &[u8]) -> Vec<[f32; 3]> {
    let mut seeds = Vec::with_capacity(16);
    let step_x = (w / 6).max(1);
    let step_y = (h / 6).max(1);
    let mut push_unique = |rgb: [f32; 3]| {
        if seeds.iter().all(|&s| rgb_dist(s, rgb) > 18.0) && seeds.len() < 12 {
            seeds.push(rgb);
        }
    };
    for x in (0..w).step_by(step_x) {
        push_unique(px_rgb(rgba, x));
        push_unique(px_rgb(rgba, (h - 1) * w + x));
    }
    for y in (0..h).step_by(step_y) {
        push_unique(px_rgb(rgba, y * w));
        push_unique(px_rgb(rgba, y * w + (w - 1)));
    }
    if seeds.is_empty() {
        seeds.push(px_rgb(rgba, 0));
    }
    seeds
}

fn px_rgb(rgba: &[u8], idx: usize) -> [f32; 3] {
    let b = idx * 4;
    [f32::from(rgba[b]), f32::from(rgba[b + 1]), f32::from(rgba[b + 2])]
}

fn rgb_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    (0.299 * dr * dr + 0.587 * dg * dg + 0.114 * db * db).sqrt() * 1.732
}

fn min_palette_dist(p: [f32; 3], palette: &[[f32; 3]]) -> f32 {
    palette.iter().map(|&s| rgb_dist(p, s)).fold(f32::MAX, f32::min)
}

fn morph_shift_mask(mask: &[f32], w: usize, h: usize, shift: i8) -> Vec<f32> {
    let radius = usize::from(shift.unsigned_abs().min(10));
    let dilate = shift > 0;
    let mut tmp = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(w - 1);
            let mut acc = if dilate { 0.0f32 } else { 1.0f32 };
            for nx in x0..=x1 {
                let v = mask[y * w + nx];
                acc = if dilate { acc.max(v) } else { acc.min(v) };
            }
            tmp[y * w + x] = acc;
        }
    }
    let mut out = vec![0.0f32; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius).min(h - 1);
        for x in 0..w {
            let mut acc = if dilate { 0.0f32 } else { 1.0f32 };
            for ny in y0..=y1 {
                let v = tmp[ny * w + x];
                acc = if dilate { acc.max(v) } else { acc.min(v) };
            }
            out[y * w + x] = acc;
        }
    }
    out
}

fn box_blur_mask(mask: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    if radius == 0 || w == 0 || h == 0 {
        return mask.to_vec();
    }
    let mut tmp = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(w - 1);
            let mut sum = 0.0f32;
            for nx in x0..=x1 {
                sum += mask[y * w + nx];
            }
            tmp[y * w + x] = sum / (x1 - x0 + 1) as f32;
        }
    }
    let mut out = vec![0.0f32; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius).min(h - 1);
        let denom = (y1 - y0 + 1) as f32;
        for x in 0..w {
            let mut sum = 0.0f32;
            for ny in y0..=y1 {
                sum += tmp[ny * w + x];
            }
            out[y * w + x] = sum / denom;
        }
    }
    out
}

fn composite_with_mask(width: u32, height: u32, rgba: &[u8], mask: &[f32], params: &BgRemoveParams) -> Vec<u8> {
    let n = (width as usize) * (height as usize);
    let mut out = vec![0u8; n * 4];

    if params.preview_mode == BgPreviewMode::AlphaMask {
        for (i, &m) in mask.iter().enumerate() {
            let v = (m.clamp(0.0, 1.0) * 255.0).round() as u8;
            let b = i * 4;
            out[b] = v;
            out[b + 1] = v;
            out[b + 2] = v;
            out[b + 3] = 255;
        }
        return out;
    }

    let blurred_bg = if params.output_mode == BgOutputMode::BlurBackground {
        RgbaImage::from_raw(width, height, rgba.to_vec())
            .map(|img| blur(&img, f32::from(params.blur_radius.clamp(1, 30))).into_raw())
    } else {
        None
    };

    for (i, &m) in mask.iter().enumerate() {
        let fg_a = m.clamp(0.0, 1.0);
        let b = i * 4;
        let orig_a = f32::from(rgba[b + 3]) / 255.0;
        match params.output_mode {
            BgOutputMode::Transparent => {
                out[b] = rgba[b];
                out[b + 1] = rgba[b + 1];
                out[b + 2] = rgba[b + 2];
                out[b + 3] = (fg_a * orig_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            BgOutputMode::SolidColor => {
                let bg = params.replace_color;
                for c in 0..3 {
                    let v = f32::from(rgba[b + c]) * fg_a + f32::from(bg[c]) * (1.0 - fg_a);
                    out[b + c] = v.round().clamp(0.0, 255.0) as u8;
                }
                out[b + 3] = 255;
            }
            BgOutputMode::BlurBackground => {
                if let Some(ref bg_buf) = blurred_bg {
                    for c in 0..3 {
                        let v = f32::from(rgba[b + c]) * fg_a + f32::from(bg_buf[b + c]) * (1.0 - fg_a);
                        out[b + c] = v.round().clamp(0.0, 255.0) as u8;
                    }
                    out[b + 3] = 255;
                }
            }
        }
    }
    out
}

/// Removes background and encodes into `fmt` (`png`, `jpeg`, `webp`, `bmp`, `tiff`, `pdf`).
pub fn remove_background_and_encode(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    params: &BgRemoveParams,
    fmt: &str,
    quality: u8,
) -> Result<(u32, u32, Vec<u8>)> {
    let mut save_params = params.clone();
    save_params.preview_mode = BgPreviewMode::Composite;
    let out = remove_background_rgba(width, height, rgba, &save_params)?;
    let img = RgbaImage::from_raw(width, height, out)
        .ok_or_else(|| EngineError::Failed("invalid image buffer dimensions".to_string()))?;
    let bytes = encode_rgba_image(&img, fmt, quality)?;
    Ok((width, height, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_auto_removes_uniform_border_background_and_keeps_center_subject() -> Result<()> {
        let (w, h) = (32u32, 32u32);
        let mut rgba = [245u8, 245, 245, 255].repeat((w * h) as usize);
        // Red subject in center [10..22, 10..22]
        for y in 10..22 {
            for x in 10..22 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i] = 210;
                rgba[i + 1] = 30;
                rgba[i + 2] = 30;
            }
        }
        let params = BgRemoveParams { feather_px: 0, ..Default::default() };
        let out = remove_background_rgba(w, h, rgba, &params)?;
        // Corner should be transparent
        assert_eq!(out[3], 0);
        // Center subject should remain opaque
        let c = ((16 * w + 16) * 4) as usize;
        assert_eq!(out[c + 3], 255);
        Ok(())
    }

    #[test]
    fn solid_color_output_replaces_background() -> Result<()> {
        let (w, h) = (24u32, 24u32);
        let mut rgba = [0u8, 255, 0, 255].repeat((w * h) as usize);
        for y in 8..16 {
            for x in 8..16 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i] = 40;
                rgba[i + 1] = 40;
                rgba[i + 2] = 220;
            }
        }
        let params = BgRemoveParams {
            engine: BgEngineMode::ColorKey,
            key_color: [0, 255, 0, 255],
            feather_px: 0,
            output_mode: BgOutputMode::SolidColor,
            replace_color: [20, 30, 40, 255],
            ..Default::default()
        };
        let out = remove_background_rgba(w, h, rgba, &params)?;
        assert_eq!(&out[0..4], &[20, 30, 40, 255]);
        let c = ((12 * w + 12) * 4) as usize;
        assert_eq!(&out[c..c + 3], &[40, 40, 220]);
        Ok(())
    }

    #[test]
    fn anime_models_have_expected_cli_names() {
        assert_eq!(RembgModel::IsnetAnime.as_cli_name(), "isnet-anime");
        assert_eq!(RembgModel::BirefnetMassive.as_cli_name(), "birefnet-massive");
        assert_eq!(RembgModel::BriaRmbg.as_cli_name(), "bria-rmbg");
        assert!(RembgModel::ALL.contains(&RembgModel::IsnetAnime));
    }

    #[test]
    fn resolve_rembg_command_supports_venv_bin_and_python_fallback()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let base = std::env::temp_dir().join(format!("koga_rembg_venv_test_{}", std::process::id()));
        let bin = base.join("bin");
        std::fs::create_dir_all(&bin)?;
        let py = bin.join("python3");
        std::fs::write(&py, "#!/bin/sh\n")?;
        let exe_py = resolve_rembg_command(base.to_str()).ok_or("expected python fallback")?;
        assert_eq!(exe_py.program, py);
        assert_eq!(exe_py.prefix_args, vec!["-m", "rembg"]);
        assert_eq!(exe_py.venv_dir.as_deref(), Some(base.as_path()));

        let rembg_bin = bin.join("rembg");
        std::fs::write(&rembg_bin, "#!/bin/sh\n")?;
        let exe_bin = resolve_rembg_command(base.to_str()).ok_or("expected rembg bin")?;
        assert_eq!(exe_bin.program, rembg_bin);
        assert!(exe_bin.prefix_args.is_empty());

        let missing = base.join("does-not-exist");
        assert!(resolve_rembg_command(missing.to_str()).is_none());

        let _ = std::fs::remove_dir_all(&base);
        Ok(())
    }
}
