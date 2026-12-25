//! Undoable non-destructive Denoise tool state & commands (`L2`, zero GUI).

use std::fs;
use std::path::{Path, PathBuf};

use photon_image_viewer_codecs::{DenoiseMethod, DenoiseParams, denoise_and_encode_rgba, estimate_noise_level};
use photon_image_viewer_engine_core::registry::{CommandSpec, Table, parse_params};
use photon_image_viewer_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_image_viewer_engine_ui::UiState;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::state::ViewerState;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DenoiseMethodKind {
    #[default]
    Fast,
    Despeckle,
    Balanced,
}

impl DenoiseMethodKind {
    pub const ALL: &'static [Self] = &[Self::Fast, Self::Despeckle, Self::Balanced];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Despeckle => "despeckle",
            Self::Balanced => "balanced",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Fast => "viewer.denoise.method.fast",
            Self::Despeckle => "viewer.denoise.method.despeckle",
            Self::Balanced => "viewer.denoise.method.balanced",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "fast" | "guided" => Some(Self::Fast),
            "despeckle" | "median" => Some(Self::Despeckle),
            "balanced" | "wavelet" => Some(Self::Balanced),
            _ => None,
        }
    }

    pub const fn to_codec(self) -> DenoiseMethod {
        match self {
            Self::Fast => DenoiseMethod::Fast,
            Self::Despeckle => DenoiseMethod::Despeckle,
            Self::Balanced => DenoiseMethod::Balanced,
        }
    }
}

/// Undoable state slot for the Denoise Extra Tool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DenoiseState {
    pub enabled: bool,
    pub saved: bool,
    pub preview_baked: bool,
    pub method: DenoiseMethodKind,
    pub luma: u8,
    pub chroma: u8,
    pub detail: u8,
    pub strength: u8,
}

impl Default for DenoiseState {
    fn default() -> Self {
        Self {
            enabled: false,
            saved: false,
            preview_baked: false,
            method: DenoiseMethodKind::Fast,
            luma: 30,
            chroma: 55,
            detail: 20,
            strength: 100,
        }
    }
}

impl DenoiseState {
    pub const fn to_params(&self) -> DenoiseParams {
        DenoiseParams {
            method: self.method.to_codec(),
            luma: self.luma,
            chroma: self.chroma,
            detail: self.detail,
            strength: self.strength,
        }
    }

    pub const fn is_modified(&self) -> bool {
        self.enabled && !self.saved && self.strength > 0 && (self.luma > 0 || self.chroma > 0)
    }
}

fn has_image(s: &Session) -> std::result::Result<(), String> {
    if s.slot::<ViewerState>().is_ok_and(|v| v.image.is_some()) { Ok(()) } else { Err("no image loaded".to_string()) }
}

fn format_from_path(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "jpeg",
        "webp" => "webp",
        "bmp" => "bmp",
        "tif" | "tiff" => "tiff",
        "pdf" => "pdf",
        _ => "png",
    }
}

pub fn denoise_table() -> Table {
    ("engine-viewer-denoise", || {
        vec![
            CommandSpec {
                id: "viewer.denoise.setParams",
                label: "Set Denoise Params",
                summary: "Update denoise method, luma, chroma, detail, or strength (undoable)",
                params_schema: json!({
                    "type": "object",
                    "properties": {
                        "enabled": { "type": "boolean" },
                        "method": { "type": "string", "enum": ["fast", "despeckle", "balanced"] },
                        "luma": { "type": "integer", "minimum": 0, "maximum": 100 },
                        "chroma": { "type": "integer", "minimum": 0, "maximum": 100 },
                        "detail": { "type": "integer", "minimum": 0, "maximum": 100 },
                        "strength": { "type": "integer", "minimum": 0, "maximum": 100 }
                    }
                }),
                enabled: has_image,
                run: cmd_denoise_set_params,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.denoise.autoEstimate",
                label: "Auto Estimate Noise",
                summary: "Estimate image noise via Laplacian MAD and set suggested luma/chroma values",
                params_schema: json!({ "type": "object" }),
                enabled: has_image,
                run: cmd_denoise_auto_estimate,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.denoise.reset",
                label: "Reset Denoise",
                summary: "Reset denoise parameters to defaults",
                params_schema: json!({ "type": "object" }),
                enabled: has_image,
                run: cmd_denoise_reset,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.denoise.save",
                label: "Save Denoised Image",
                summary: "Apply denoise at full resolution and save to disk (or overwrite active image)",
                params_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "quality": { "type": "integer", "minimum": 1, "maximum": 100 }
                    }
                }),
                enabled: has_image,
                run: cmd_denoise_save,
                journal: true,
                undoable: false,
            },
        ]
    })
}

fn cmd_denoise_set_params(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize, Default)]
    struct P {
        enabled: Option<bool>,
        method: Option<String>,
        luma: Option<u8>,
        chroma: Option<u8>,
        detail: Option<u8>,
        strength: Option<u8>,
    }
    let p: P = parse_params("viewer.denoise.setParams", params)?;
    let st = s.slot_mut::<DenoiseState>()?;
    if let Some(v) = p.enabled {
        st.enabled = v;
    }
    if let Some(raw) = p.method {
        st.method = DenoiseMethodKind::from_id(&raw).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.denoise.setParams".to_string(),
            message: format!("unknown denoise method `{raw}`"),
        })?;
    }
    if let Some(v) = p.luma {
        st.luma = v.min(100);
    }
    if let Some(v) = p.chroma {
        st.chroma = v.min(100);
    }
    if let Some(v) = p.detail {
        st.detail = v.min(100);
    }
    if let Some(v) = p.strength {
        st.strength = v.min(100);
    }
    st.saved = false;
    st.preview_baked = false;
    Ok(serde_json::to_value(st.clone()).unwrap_or(Value::Null))
}

fn cmd_denoise_auto_estimate(s: &mut Session, _: &Value) -> Result<Value> {
    let est = {
        let v = s.slot::<ViewerState>()?;
        let img = v.image.as_ref().ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?;
        estimate_noise_level(img.overview_width, img.overview_height, &img.rgba8)
    };
    let suggested_chroma = (u16::from(est) + 20).min(100) as u8;
    let st = s.slot_mut::<DenoiseState>()?;
    st.luma = est;
    st.chroma = suggested_chroma;
    st.saved = false;
    st.preview_baked = false;
    Ok(json!({ "luma": est, "chroma": suggested_chroma }))
}

fn cmd_denoise_reset(s: &mut Session, _: &Value) -> Result<Value> {
    let enabled = s.slot::<DenoiseState>()?.enabled;
    let st = s.slot_mut::<DenoiseState>()?;
    *st = DenoiseState { enabled, ..DenoiseState::default() };
    Ok(serde_json::to_value(st.clone()).unwrap_or(Value::Null))
}

fn cmd_denoise_save(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        path: Option<String>,
        #[serde(default = "default_quality")]
        quality: u8,
    }
    let p: P = parse_params("viewer.denoise.save", params)?;
    let (src_path, w, h, rgba) = {
        let v = s.slot::<ViewerState>()?;
        let img = v.image.as_ref().ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?;
        let (w, h, rgba) = if let Some(lvl0) = img.pyramid.as_ref().and_then(|pyr| pyr.first()) {
            (lvl0.width, lvl0.height, lvl0.rgba8.as_ref().clone())
        } else {
            (img.overview_width, img.overview_height, img.rgba8.as_ref().clone())
        };
        (img.path.clone(), w, h, rgba)
    };
    let dn_params = s.slot::<DenoiseState>()?.to_params();
    let custom_path = p.path.filter(|raw| !raw.trim().is_empty()).map(PathBuf::from);
    let is_overwrite = custom_path.is_none();
    let out_path = custom_path.unwrap_or(src_path);
    let fmt = format_from_path(&out_path);
    let quality = p.quality.clamp(1, 100);
    let (out_w, out_h, bytes) = denoise_and_encode_rgba(w, h, rgba, &dn_params, fmt, quality)?;
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| EngineError::Failed(format!("failed to create directory `{}`: {e}", parent.display())))?;
    }
    fs::write(&out_path, &bytes)
        .map_err(|e| EngineError::Failed(format!("failed to write `{}`: {e}", out_path.display())))?;

    if let Ok(st) = s.slot_mut::<DenoiseState>() {
        st.saved = true;
    }
    if is_overwrite && fmt != "pdf" {
        if let Ok(v) = s.slot_mut::<ViewerState>() {
            v.playlist_epoch = v.playlist_epoch.saturating_add(1);
            v.just_saved_tool = Some(crate::state::ExtraToolKind::Denoise);
        }
        let _ = crate::handlers::cmd_open_file(s, &json!({ "path": out_path.to_string_lossy() }));
    }

    let msg = {
        let ui = s.slot::<UiState>()?;
        let name = out_path.file_name().and_then(|n| n.to_str()).unwrap_or("image");
        ui.tr("viewer.denoise.saved").replace("{file}", name)
    };
    let _ = s.execute(CommandInvocation::new("ui.notice.push", json!({ "message": msg })));
    Ok(json!({ "path": out_path, "width": out_w, "height": out_h, "bytes": bytes.len(), "format": fmt }))
}

const fn default_quality() -> u8 {
    92
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use photon_image_viewer_engine_core::registry::Install;

    use super::*;
    use crate::state::LoadedImage;

    #[test]
    fn denoise_params_and_auto_estimate_are_undoable() -> Result<()> {
        let mut install = Install::new();
        photon_image_viewer_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        if let Ok(v) = s.slot_mut::<ViewerState>() {
            v.image = Some(LoadedImage {
                path: PathBuf::from("noisy.png"),
                name: "noisy.png".to_string(),
                mime_type: "image/png".to_string(),
                width: 32,
                height: 32,
                overview_width: 32,
                overview_height: 32,
                rgba8: Arc::new(vec![128; 32 * 32 * 4]),
                pyramid: None,
                generation: 1,
            });
        }
        s.execute(CommandInvocation::new(
            "viewer.denoise.setParams",
            json!({ "enabled": true, "method": "balanced", "luma": 44, "chroma": 70 }),
        ))?;
        let st = s.slot::<DenoiseState>()?;
        assert!(st.enabled);
        assert_eq!(st.method, DenoiseMethodKind::Balanced);
        assert_eq!(st.luma, 44);

        s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
        assert_eq!(s.slot::<DenoiseState>()?.luma, 30);
        assert_eq!(s.slot::<DenoiseState>()?.method, DenoiseMethodKind::Fast);

        s.execute(CommandInvocation::new("viewer.denoise.autoEstimate", json!({})))?;
        assert!(s.slot::<DenoiseState>()?.chroma >= s.slot::<DenoiseState>()?.luma);
        Ok(())
    }
}
