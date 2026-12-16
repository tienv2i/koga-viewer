//! Undoable non-destructive Gemini Logo / Watermark Remover state and commands (`L2`, zero GUI).

use std::fs;
use std::path::{Path, PathBuf};

use koga_viewer_codecs::{
    EditCropRect, GeminiCorner, GeminiRemoveMode, GeminiWatermarkParams, compute_gemini_roi,
    remove_gemini_watermark_and_encode,
};
use koga_viewer_engine_core::registry::{CommandSpec, Table, parse_params};
use koga_viewer_engine_core::{CommandInvocation, EngineError, Result, Session};
use koga_viewer_engine_ui::UiState;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::state::ViewerState;

/// Serializable corner selector for Gemini watermark removal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeminiCornerKind {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

impl GeminiCornerKind {
    pub const ALL: &'static [Self] = &[Self::BottomRight, Self::BottomLeft, Self::TopRight, Self::TopLeft];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BottomRight => "bottom_right",
            Self::BottomLeft => "bottom_left",
            Self::TopRight => "top_right",
            Self::TopLeft => "top_left",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "bottom_right" | "br" => Some(Self::BottomRight),
            "bottom_left" | "bl" => Some(Self::BottomLeft),
            "top_right" | "tr" => Some(Self::TopRight),
            "top_left" | "tl" => Some(Self::TopLeft),
            _ => None,
        }
    }

    pub const fn to_codec(self) -> GeminiCorner {
        match self {
            Self::BottomRight => GeminiCorner::BottomRight,
            Self::BottomLeft => GeminiCorner::BottomLeft,
            Self::TopRight => GeminiCorner::TopRight,
            Self::TopLeft => GeminiCorner::TopLeft,
        }
    }
}

/// Serializable algorithm mode for Gemini watermark removal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeminiModeKind {
    #[default]
    Auto,
    Inpaint,
}

impl GeminiModeKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Inpaint => "inpaint",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "inpaint" => Some(Self::Inpaint),
            _ => None,
        }
    }

    pub const fn to_codec(self) -> GeminiRemoveMode {
        match self {
            Self::Auto => GeminiRemoveMode::Auto,
            Self::Inpaint => GeminiRemoveMode::Inpaint,
        }
    }
}

/// Undoable non-destructive Gemini Logo Remover state stored in its own `engine-core` slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeminiWatermarkState {
    pub enabled: bool,
    pub auto_region: bool,
    pub corner: GeminiCornerKind,
    pub size_px: u32,
    pub margin_x: u32,
    pub margin_y: u32,
    pub strength: u8,
    pub mode: GeminiModeKind,
    pub show_region: bool,
}

impl Default for GeminiWatermarkState {
    fn default() -> Self {
        Self {
            enabled: false,
            auto_region: true,
            corner: GeminiCornerKind::BottomRight,
            size_px: 64,
            margin_x: 32,
            margin_y: 32,
            strength: 100,
            mode: GeminiModeKind::Auto,
            show_region: true,
        }
    }
}

impl GeminiWatermarkState {
    pub const fn to_params(&self) -> GeminiWatermarkParams {
        GeminiWatermarkParams {
            auto_region: self.auto_region,
            corner: self.corner.to_codec(),
            size_px: self.size_px,
            margin_x: self.margin_x,
            margin_y: self.margin_y,
            strength: self.strength,
            mode: self.mode.to_codec(),
        }
    }

    pub fn roi(&self, img_w: u32, img_h: u32) -> EditCropRect {
        compute_gemini_roi(img_w, img_h, &self.to_params())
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

/// Command table for non-destructive Gemini Logo / Watermark Remover (`undoable: true`).
pub fn gemini_table() -> Table {
    ("viewer.gemini", || {
        vec![
            CommandSpec {
                id: "viewer.gemini.setParams",
                label: "Configure Gemini Dewatermark",
                summary: "Update non-destructive Gemini Logo Remover parameters (undoable)",
                params_schema: json!({
                    "type": "object",
                    "properties": {
                        "enabled": { "type": "boolean" },
                        "auto_region": { "type": "boolean" },
                        "corner": { "type": "string" },
                        "size_px": { "type": "integer" },
                        "margin_x": { "type": "integer" },
                        "margin_y": { "type": "integer" },
                        "strength": { "type": "integer" },
                        "mode": { "type": "string" },
                        "show_region": { "type": "boolean" }
                    }
                }),
                enabled: has_image,
                run: cmd_gemini_set_params,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.gemini.reset",
                label: "Reset Gemini Dewatermark",
                summary: "Reset Gemini Logo Remover parameters to defaults (undoable)",
                params_schema: json!({ "type": "object" }),
                enabled: has_image,
                run: cmd_gemini_reset,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.gemini.save",
                label: "Save Gemini Dewatermarked Image",
                summary: "Apply Gemini watermark removal to full-resolution image and save to disk",
                params_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "quality": { "type": "integer" }
                    }
                }),
                enabled: has_image,
                run: cmd_gemini_save,
                journal: true,
                undoable: false,
            },
        ]
    })
}

fn cmd_gemini_set_params(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        enabled: Option<bool>,
        auto_region: Option<bool>,
        corner: Option<String>,
        size_px: Option<u32>,
        margin_x: Option<u32>,
        margin_y: Option<u32>,
        strength: Option<u8>,
        mode: Option<String>,
        show_region: Option<bool>,
    }
    let p: P = parse_params("viewer.gemini.setParams", params)?;
    let st = s.slot_mut::<GeminiWatermarkState>()?;
    if let Some(v) = p.enabled {
        st.enabled = v;
    }
    if let Some(v) = p.auto_region {
        st.auto_region = v;
    }
    if let Some(raw) = p.corner {
        st.corner = GeminiCornerKind::from_id(&raw).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.gemini.setParams".to_string(),
            message: format!("unknown corner `{raw}`"),
        })?;
    }
    if let Some(v) = p.size_px {
        st.size_px = v.clamp(8, 512);
    }
    if let Some(v) = p.margin_x {
        st.margin_x = v.min(512);
    }
    if let Some(v) = p.margin_y {
        st.margin_y = v.min(512);
    }
    if let Some(v) = p.strength {
        st.strength = v.min(100);
    }
    if let Some(raw) = p.mode {
        st.mode = GeminiModeKind::from_id(&raw).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.gemini.setParams".to_string(),
            message: format!("unknown mode `{raw}`"),
        })?;
    }
    if let Some(v) = p.show_region {
        st.show_region = v;
    }
    Ok(json!({ "enabled": st.enabled, "strength": st.strength, "mode": st.mode.as_str() }))
}

fn cmd_gemini_reset(s: &mut Session, _: &Value) -> Result<Value> {
    *s.slot_mut::<GeminiWatermarkState>()? = GeminiWatermarkState::default();
    Ok(json!({ "reset": true }))
}

fn cmd_gemini_save(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        path: Option<String>,
        #[serde(default = "default_quality")]
        quality: u8,
    }
    let p: P = parse_params("viewer.gemini.save", params)?;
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
    let gm_params = s.slot::<GeminiWatermarkState>()?.to_params();
    let out_path = p.path.filter(|raw| !raw.trim().is_empty()).map_or(src_path, PathBuf::from);
    let fmt = format_from_path(&out_path);
    let quality = p.quality.clamp(1, 100);
    let (out_w, out_h, bytes) = remove_gemini_watermark_and_encode(w, h, rgba, &gm_params, fmt, quality)?;
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| EngineError::Failed(format!("failed to create directory `{}`: {e}", parent.display())))?;
    }
    fs::write(&out_path, &bytes)
        .map_err(|e| EngineError::Failed(format!("failed to write `{}`: {e}", out_path.display())))?;

    let msg = {
        let ui = s.slot::<UiState>()?;
        let name = out_path.file_name().and_then(|n| n.to_str()).unwrap_or("image");
        ui.tr("viewer.gemini.saved").replace("{file}", name)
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

    use koga_viewer_engine_core::registry::Install;

    use super::*;
    use crate::state::LoadedImage;

    #[test]
    fn gemini_params_are_undoable() -> Result<()> {
        let mut install = Install::new();
        koga_viewer_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        if let Ok(v) = s.slot_mut::<ViewerState>() {
            v.image = Some(LoadedImage {
                path: PathBuf::from("gen.png"),
                name: "gen.png".to_string(),
                mime_type: "image/png".to_string(),
                width: 1024,
                height: 1024,
                overview_width: 1024,
                overview_height: 1024,
                rgba8: Arc::new(vec![64; 1024 * 1024 * 4]),
                pyramid: None,
                generation: 1,
            });
        }
        s.execute(CommandInvocation::new(
            "viewer.gemini.setParams",
            json!({ "enabled": true, "mode": "inpaint", "strength": 85 }),
        ))?;
        assert!(s.slot::<GeminiWatermarkState>()?.enabled);
        assert_eq!(s.slot::<GeminiWatermarkState>()?.strength, 85);

        s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
        assert!(!s.slot::<GeminiWatermarkState>()?.enabled);
        assert_eq!(s.slot::<GeminiWatermarkState>()?.strength, 100);
        Ok(())
    }
}
