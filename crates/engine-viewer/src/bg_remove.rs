//! Undoable non-destructive Background Remover (native ONNX + built-in matting) state & commands (`L2`).

use std::fs;
use std::path::{Path, PathBuf};

use photon_image_viewer_codecs::{
    BgEngineMode, BgOutputMode, BgPreviewMode, BgRemoveParams, RembgModel, remove_background_and_encode,
};
use photon_image_viewer_engine_core::registry::{CommandSpec, Table, parse_params};
use photon_image_viewer_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_image_viewer_engine_ui::UiState;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::state::ViewerState;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BgEngineKind {
    #[default]
    SmartAuto,
    ColorKey,
    Onnx,
}

impl BgEngineKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SmartAuto => "smart_auto",
            Self::ColorKey => "color_key",
            Self::Onnx => "onnx",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "smart_auto" | "auto" => Some(Self::SmartAuto),
            "color_key" | "chroma" => Some(Self::ColorKey),
            "onnx" | "ai" | "rembg_cli" | "rembg" => Some(Self::Onnx),
            _ => None,
        }
    }

    pub const fn to_codec(self) -> BgEngineMode {
        match self {
            Self::SmartAuto => BgEngineMode::SmartAuto,
            Self::ColorKey => BgEngineMode::ColorKey,
            Self::Onnx => BgEngineMode::Onnx,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RembgModelKind {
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

impl RembgModelKind {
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

    pub const fn as_str(self) -> &'static str {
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

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "u2net" => Some(Self::U2Net),
            "isnet-general-use" | "isnet" => Some(Self::IsnetGeneral),
            "isnet-anime" | "anime" => Some(Self::IsnetAnime),
            "birefnet-general" | "birefnet" => Some(Self::BirefnetGeneral),
            "birefnet-massive" | "massive" => Some(Self::BirefnetMassive),
            "bria-rmbg" | "bria" => Some(Self::BriaRmbg),
            "u2net_human_seg" | "human" => Some(Self::U2NetHuman),
            "silueta" => Some(Self::Silueta),
            _ => None,
        }
    }

    pub const fn to_codec(self) -> RembgModel {
        match self {
            Self::U2Net => RembgModel::U2Net,
            Self::IsnetGeneral => RembgModel::IsnetGeneral,
            Self::IsnetAnime => RembgModel::IsnetAnime,
            Self::BirefnetGeneral => RembgModel::BirefnetGeneral,
            Self::BirefnetMassive => RembgModel::BirefnetMassive,
            Self::BriaRmbg => RembgModel::BriaRmbg,
            Self::U2NetHuman => RembgModel::U2NetHuman,
            Self::Silueta => RembgModel::Silueta,
        }
    }

    pub const fn approx_size_mb(self) -> u16 {
        self.to_codec().approx_size_mb()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BgOutputKind {
    #[default]
    Transparent,
    SolidColor,
    BlurBackground,
}

impl BgOutputKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Transparent => "transparent",
            Self::SolidColor => "solid_color",
            Self::BlurBackground => "blur_background",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "transparent" => Some(Self::Transparent),
            "solid_color" | "color" => Some(Self::SolidColor),
            "blur_background" | "blur" => Some(Self::BlurBackground),
            _ => None,
        }
    }

    pub const fn to_codec(self) -> BgOutputMode {
        match self {
            Self::Transparent => BgOutputMode::Transparent,
            Self::SolidColor => BgOutputMode::SolidColor,
            Self::BlurBackground => BgOutputMode::BlurBackground,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BgPreviewKind {
    #[default]
    Composite,
    AlphaMask,
}

impl BgPreviewKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Composite => "composite",
            Self::AlphaMask => "alpha_mask",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "composite" => Some(Self::Composite),
            "alpha_mask" | "mask" => Some(Self::AlphaMask),
            _ => None,
        }
    }

    pub const fn to_codec(self) -> BgPreviewMode {
        match self {
            Self::Composite => BgPreviewMode::Composite,
            Self::AlphaMask => BgPreviewMode::AlphaMask,
        }
    }
}

/// Undoable non-destructive Background Remover state stored in its own `engine-core` slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BgRemoveState {
    pub enabled: bool,
    pub engine: BgEngineKind,
    pub rembg_model: RembgModelKind,
    pub tolerance: u8,
    pub feather_px: u8,
    pub edge_shift: i8,
    pub contiguous: bool,
    pub invert_mask: bool,
    pub key_color: [u8; 4],
    pub output_mode: BgOutputKind,
    pub replace_color: [u8; 4],
    pub blur_radius: u8,
    pub preview_mode: BgPreviewKind,
    #[serde(skip)]
    pub saved: bool,
    #[serde(skip)]
    pub preview_baked: bool,
}

impl Default for BgRemoveState {
    fn default() -> Self {
        Self {
            enabled: false,
            engine: BgEngineKind::SmartAuto,
            rembg_model: RembgModelKind::U2Net,
            tolerance: 28,
            feather_px: 2,
            edge_shift: 0,
            contiguous: true,
            invert_mask: false,
            key_color: [255, 255, 255, 255],
            output_mode: BgOutputKind::Transparent,
            replace_color: [255, 255, 255, 255],
            blur_radius: 10,
            preview_mode: BgPreviewKind::Composite,
            saved: false,
            preview_baked: false,
        }
    }
}

impl BgRemoveState {
    pub fn has_custom_params(&self) -> bool {
        let def = Self::default();
        self.engine != def.engine
            || self.rembg_model != def.rembg_model
            || self.tolerance != def.tolerance
            || self.feather_px != def.feather_px
            || self.edge_shift != def.edge_shift
            || self.contiguous != def.contiguous
            || self.invert_mask != def.invert_mask
            || self.key_color != def.key_color
            || self.output_mode != def.output_mode
            || self.replace_color != def.replace_color
            || self.blur_radius != def.blur_radius
            || self.preview_mode != def.preview_mode
    }

    pub fn to_params(&self) -> BgRemoveParams {
        BgRemoveParams {
            engine: self.engine.to_codec(),
            rembg_model: self.rembg_model.to_codec(),
            tolerance: self.tolerance,
            feather_px: self.feather_px,
            edge_shift: self.edge_shift,
            contiguous: self.contiguous,
            invert_mask: self.invert_mask,
            key_color: self.key_color,
            output_mode: self.output_mode.to_codec(),
            replace_color: self.replace_color,
            blur_radius: self.blur_radius,
            preview_mode: self.preview_mode.to_codec(),
        }
    }
}

fn has_image(s: &Session) -> std::result::Result<(), String> {
    if s.slot::<ViewerState>().ok().is_some_and(|v| v.image.is_some()) {
        Ok(())
    } else {
        Err("no image loaded".to_string())
    }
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

pub fn bg_remove_table() -> Table {
    ("viewer.bg", || {
        vec![
            CommandSpec {
                id: "viewer.bg.setParams",
                label: "Configure Background Remover",
                summary: "Update non-destructive Background Remover parameters (undoable)",
                params_schema: json!({ "type": "object" }),
                enabled: has_image,
                run: cmd_bg_set_params,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.bg.reset",
                label: "Reset Background Remover",
                summary: "Reset Background Remover parameters to defaults (undoable)",
                params_schema: json!({ "type": "object" }),
                enabled: has_image,
                run: cmd_bg_reset,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.bg.save",
                label: "Save Background Removed Image",
                summary: "Apply Background Removal to full-resolution image and save to disk",
                params_schema: json!({
                    "type": "object",
                    "properties": { "path": { "type": "string" }, "quality": { "type": "integer" } }
                }),
                enabled: has_image,
                run: cmd_bg_save,
                journal: true,
                undoable: false,
            },
        ]
    })
}

fn cmd_bg_set_params(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        enabled: Option<bool>,
        engine: Option<String>,
        rembg_model: Option<String>,
        tolerance: Option<u8>,
        feather_px: Option<u8>,
        edge_shift: Option<i8>,
        contiguous: Option<bool>,
        invert_mask: Option<bool>,
        key_color: Option<[u8; 4]>,
        output_mode: Option<String>,
        replace_color: Option<[u8; 4]>,
        blur_radius: Option<u8>,
        preview_mode: Option<String>,
    }
    let p: P = parse_params("viewer.bg.setParams", params)?;
    let st = s.slot_mut::<BgRemoveState>()?;
    if let Some(v) = p.enabled {
        st.enabled = v;
    }
    if let Some(raw) = p.engine {
        st.engine = BgEngineKind::from_id(&raw).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.bg.setParams".to_string(),
            message: format!("unknown engine `{raw}`"),
        })?;
    }
    if let Some(raw) = p.rembg_model {
        st.rembg_model = RembgModelKind::from_id(&raw).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.bg.setParams".to_string(),
            message: format!("unknown rembg model `{raw}`"),
        })?;
    }
    if let Some(v) = p.tolerance {
        st.tolerance = v.clamp(1, 100);
    }
    if let Some(v) = p.feather_px {
        st.feather_px = v.min(20);
    }
    if let Some(v) = p.edge_shift {
        st.edge_shift = v.clamp(-10, 10);
    }
    if let Some(v) = p.contiguous {
        st.contiguous = v;
    }
    if let Some(v) = p.invert_mask {
        st.invert_mask = v;
    }
    if let Some(c) = p.key_color {
        st.key_color = c;
    }
    if let Some(raw) = p.output_mode {
        st.output_mode = BgOutputKind::from_id(&raw).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.bg.setParams".to_string(),
            message: format!("unknown output_mode `{raw}`"),
        })?;
    }
    if let Some(c) = p.replace_color {
        st.replace_color = c;
    }
    if let Some(v) = p.blur_radius {
        st.blur_radius = v.clamp(1, 30);
    }
    if let Some(raw) = p.preview_mode {
        st.preview_mode = BgPreviewKind::from_id(&raw).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.bg.setParams".to_string(),
            message: format!("unknown preview_mode `{raw}`"),
        })?;
    }
    st.saved = false;
    st.preview_baked = false;
    Ok(json!({ "enabled": st.enabled, "engine": st.engine.as_str() }))
}

fn cmd_bg_reset(s: &mut Session, _: &Value) -> Result<Value> {
    *s.slot_mut::<BgRemoveState>()? = BgRemoveState::default();
    crate::extra_tools::sync_extra_tool_activation(s);
    Ok(json!({ "reset": true }))
}

fn cmd_bg_save(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        path: Option<String>,
        #[serde(default = "default_quality")]
        quality: u8,
    }
    let p: P = parse_params("viewer.bg.save", params)?;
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
    let bg_params = s.slot::<BgRemoveState>()?.to_params();
    let custom_path = p.path.filter(|raw| !raw.trim().is_empty()).map(PathBuf::from);
    let is_overwrite = custom_path.is_none();
    let out_path = custom_path.unwrap_or(src_path);
    let fmt = format_from_path(&out_path);
    let quality = p.quality.clamp(1, 100);
    let (out_w, out_h, bytes) = remove_background_and_encode(w, h, rgba, &bg_params, fmt, quality)?;
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| EngineError::Failed(format!("failed to create directory `{}`: {e}", parent.display())))?;
    }
    fs::write(&out_path, &bytes)
        .map_err(|e| EngineError::Failed(format!("failed to write `{}`: {e}", out_path.display())))?;

    if let Ok(st) = s.slot_mut::<BgRemoveState>() {
        st.saved = true;
    }
    if is_overwrite && fmt != "pdf" {
        if let Ok(v) = s.slot_mut::<ViewerState>() {
            v.playlist_epoch = v.playlist_epoch.saturating_add(1);
            v.just_saved_tool = Some(crate::state::ExtraToolKind::AiBackgroundRemover);
        }
        let _ = crate::handlers::cmd_open_file(s, &json!({ "path": out_path.to_string_lossy() }));
    }

    let msg = {
        let ui = s.slot::<UiState>()?;
        let name = out_path.file_name().and_then(|n| n.to_str()).unwrap_or("image");
        ui.tr("viewer.bg.saved").replace("{file}", name)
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
    fn bg_remove_params_are_undoable() -> Result<()> {
        let mut install = Install::new();
        photon_image_viewer_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        if let Ok(v) = s.slot_mut::<ViewerState>() {
            v.image = Some(LoadedImage {
                path: PathBuf::from("photo.png"),
                name: "photo.png".to_string(),
                mime_type: "image/png".to_string(),
                width: 64,
                height: 64,
                overview_width: 64,
                overview_height: 64,
                rgba8: Arc::new(vec![200; 64 * 64 * 4]),
                pyramid: None,
                generation: 1,
            });
        }
        s.execute(CommandInvocation::new(
            "viewer.bg.setParams",
            json!({ "enabled": true, "tolerance": 42, "output_mode": "solid_color" }),
        ))?;
        assert!(s.slot::<BgRemoveState>()?.enabled);
        assert_eq!(s.slot::<BgRemoveState>()?.tolerance, 42);

        s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
        assert!(!s.slot::<BgRemoveState>()?.enabled);
        assert_eq!(s.slot::<BgRemoveState>()?.tolerance, 28);

        s.execute(CommandInvocation::new(
            "viewer.bg.setParams",
            json!({ "engine": "onnx", "rembg_model": "isnet-anime" }),
        ))?;
        let st = s.slot::<BgRemoveState>()?;
        assert_eq!(st.engine, BgEngineKind::Onnx);
        assert_eq!(st.rembg_model, RembgModelKind::IsnetAnime);

        s.execute(CommandInvocation::new("viewer.bg.reset", json!({})))?;
        assert_eq!(s.slot::<BgRemoveState>()?.engine, BgEngineKind::SmartAuto);
        Ok(())
    }
}
