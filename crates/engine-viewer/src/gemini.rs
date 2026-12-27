//! Undoable non-destructive Gemini Logo / Watermark Remover state and commands (`L2`, zero GUI).

use std::fs;
use std::path::{Path, PathBuf};

use photon_image_viewer_codecs::{
    EditCropRect, GeminiCorner, GeminiRemoveMode, GeminiSizePreset, GeminiWatermarkParams, compute_gemini_roi,
    remove_gemini_watermark_and_encode,
};
use photon_image_viewer_engine_core::registry::{CommandSpec, Table, parse_params};
use photon_image_viewer_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_image_viewer_engine_ui::UiState;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::state::ViewerState;

/// Serializable preset size selector for Gemini watermark removal (matches Photon Painter).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeminiSizeKind {
    #[default]
    Auto,
    Banana3,
    Small,
    Large,
}

impl GeminiSizeKind {
    pub const ALL: &'static [Self] = &[Self::Auto, Self::Banana3, Self::Small, Self::Large];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Banana3 => "banana3",
            Self::Small => "small",
            Self::Large => "large",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Auto => "viewer.gemini.preset.auto",
            Self::Banana3 => "viewer.gemini.preset.banana3",
            Self::Small => "viewer.gemini.preset.small",
            Self::Large => "viewer.gemini.preset.large",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "banana3" | "banana" | "48@96" => Some(Self::Banana3),
            "small" | "48" | "48x48" => Some(Self::Small),
            "large" | "96" | "96x96" => Some(Self::Large),
            _ => None,
        }
    }

    pub const fn to_codec(self) -> GeminiSizePreset {
        match self {
            Self::Auto => GeminiSizePreset::Auto,
            Self::Banana3 => GeminiSizePreset::Banana3,
            Self::Small => GeminiSizePreset::Small,
            Self::Large => GeminiSizePreset::Large,
        }
    }

    pub const fn from_codec(preset: GeminiSizePreset) -> Self {
        match preset {
            GeminiSizePreset::Auto => Self::Auto,
            GeminiSizePreset::Banana3 => Self::Banana3,
            GeminiSizePreset::Small => Self::Small,
            GeminiSizePreset::Large => Self::Large,
        }
    }
}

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
    #[serde(default)]
    pub size_preset: GeminiSizeKind,
    #[serde(default = "default_true")]
    pub auto_detect: bool,
    #[serde(default)]
    pub force: bool,
    #[serde(default = "default_logo_value")]
    pub logo_value: u8,
    #[serde(default = "default_alpha_scale_pct")]
    pub alpha_scale_pct: u16,
    #[serde(default)]
    pub offset_x: i32,
    #[serde(default)]
    pub offset_y: i32,
    #[serde(default = "default_passes")]
    pub passes: u8,
    pub auto_region: bool,
    pub corner: GeminiCornerKind,
    pub size_px: u32,
    pub margin_x: u32,
    pub margin_y: u32,
    #[serde(default)]
    pub custom_rect: Option<EditCropRect>,
    pub strength: u8,
    pub mode: GeminiModeKind,
    #[serde(default)]
    pub show_region: bool,
    #[serde(default = "default_true")]
    pub gpu_preview: bool,
    #[serde(skip)]
    pub saved: bool,
    #[serde(skip)]
    pub preview_baked: bool,
}

const fn default_true() -> bool {
    true
}

const fn default_logo_value() -> u8 {
    255
}

const fn default_alpha_scale_pct() -> u16 {
    100
}

const fn default_passes() -> u8 {
    1
}

impl Default for GeminiWatermarkState {
    fn default() -> Self {
        Self {
            enabled: false,
            size_preset: GeminiSizeKind::Auto,
            auto_detect: true,
            force: false,
            logo_value: 255,
            alpha_scale_pct: 100,
            offset_x: 0,
            offset_y: 0,
            passes: 1,
            auto_region: true,
            corner: GeminiCornerKind::BottomRight,
            size_px: 48,
            margin_x: 32,
            margin_y: 32,
            custom_rect: None,
            strength: 100,
            mode: GeminiModeKind::Auto,
            show_region: false,
            gpu_preview: true,
            saved: false,
            preview_baked: false,
        }
    }
}

impl GeminiWatermarkState {
    pub fn has_custom_params(&self) -> bool {
        let def = Self::default();
        self.size_preset != def.size_preset
            || self.auto_detect != def.auto_detect
            || self.force != def.force
            || self.logo_value != def.logo_value
            || self.alpha_scale_pct != def.alpha_scale_pct
            || self.offset_x != def.offset_x
            || self.offset_y != def.offset_y
            || self.passes != def.passes
            || self.auto_region != def.auto_region
            || self.corner != def.corner
            || self.size_px != def.size_px
            || self.margin_x != def.margin_x
            || self.margin_y != def.margin_y
            || self.custom_rect != def.custom_rect
            || self.strength != def.strength
            || self.mode != def.mode
            || self.show_region != def.show_region
    }

    pub const fn to_params(&self) -> GeminiWatermarkParams {
        GeminiWatermarkParams {
            size_preset: self.size_preset.to_codec(),
            auto_detect: self.auto_detect,
            force: self.force,
            logo_value: self.logo_value,
            alpha_scale_pct: self.alpha_scale_pct,
            offset_x: self.offset_x,
            offset_y: self.offset_y,
            passes: self.passes,
            auto_region: self.auto_region,
            corner: self.corner.to_codec(),
            size_px: self.size_px,
            margin_x: self.margin_x,
            margin_y: self.margin_y,
            custom_rect: self.custom_rect,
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
                        "size_preset": { "type": "string" },
                        "auto_detect": { "type": "boolean" },
                        "force": { "type": "boolean" },
                        "logo_value": { "type": "integer" },
                        "alpha_scale_pct": { "type": "integer" },
                        "offset_x": { "type": "integer" },
                        "offset_y": { "type": "integer" },
                        "passes": { "type": "integer" },
                        "auto_region": { "type": "boolean" },
                        "corner": { "type": "string" },
                        "size_px": { "type": "integer" },
                        "margin_x": { "type": "integer" },
                        "margin_y": { "type": "integer" },
                        "custom_rect": {
                            "type": "object",
                            "properties": {
                                "x": { "type": "integer" },
                                "y": { "type": "integer" },
                                "width": { "type": "integer" },
                                "height": { "type": "integer" }
                            }
                        },
                        "strength": { "type": "integer" },
                        "mode": { "type": "string" },
                        "show_region": { "type": "boolean" },
                        "gpu_preview": { "type": "boolean" }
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

#[derive(Deserialize)]
struct SetGeminiParams {
    enabled: Option<bool>,
    size_preset: Option<String>,
    auto_detect: Option<bool>,
    force: Option<bool>,
    logo_value: Option<u8>,
    alpha_scale_pct: Option<u16>,
    offset_x: Option<i32>,
    offset_y: Option<i32>,
    passes: Option<u8>,
    auto_region: Option<bool>,
    corner: Option<String>,
    size_px: Option<u32>,
    margin_x: Option<u32>,
    margin_y: Option<u32>,
    custom_rect: Option<EditCropRect>,
    strength: Option<u8>,
    mode: Option<String>,
    show_region: Option<bool>,
    gpu_preview: Option<bool>,
}

fn apply_enum_params(st: &mut GeminiWatermarkState, p: &SetGeminiParams) -> Result<()> {
    if let Some(raw) = &p.size_preset {
        st.size_preset = GeminiSizeKind::from_id(raw).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.gemini.setParams".to_string(),
            message: format!("unknown size_preset `{raw}`"),
        })?;
    }
    if let Some(raw) = &p.corner {
        st.corner = GeminiCornerKind::from_id(raw).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.gemini.setParams".to_string(),
            message: format!("unknown corner `{raw}`"),
        })?;
    }
    if let Some(raw) = &p.mode {
        st.mode = GeminiModeKind::from_id(raw).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.gemini.setParams".to_string(),
            message: format!("unknown mode `{raw}`"),
        })?;
    }
    Ok(())
}

fn apply_scalar_params(st: &mut GeminiWatermarkState, p: &SetGeminiParams) {
    if let Some(v) = p.enabled {
        st.enabled = v;
    }
    if let Some(v) = p.auto_detect {
        st.auto_detect = v;
    }
    if let Some(v) = p.force {
        st.force = v;
    }
    if let Some(v) = p.logo_value {
        st.logo_value = v.clamp(128, 255);
    }
    if let Some(v) = p.alpha_scale_pct {
        st.alpha_scale_pct = v.clamp(25, 250);
    }
    if let Some(v) = p.offset_x {
        st.offset_x = v.clamp(-256, 256);
    }
    if let Some(v) = p.offset_y {
        st.offset_y = v.clamp(-256, 256);
    }
    if let Some(v) = p.passes {
        st.passes = v.clamp(1, 3);
    }
    if let Some(v) = p.auto_region {
        st.auto_region = v;
        if v {
            st.custom_rect = None;
        }
    }
    if let Some(v) = p.size_px {
        st.size_px = v.clamp(8, 2048);
        if p.custom_rect.is_none() {
            st.custom_rect = None;
        }
    }
    if let Some(v) = p.margin_x {
        st.margin_x = v.min(4096);
        if p.custom_rect.is_none() {
            st.custom_rect = None;
        }
    }
    if let Some(v) = p.margin_y {
        st.margin_y = v.min(4096);
        if p.custom_rect.is_none() {
            st.custom_rect = None;
        }
    }
    if p.corner.is_some() && p.custom_rect.is_none() {
        st.custom_rect = None;
    }
    if let Some(rect) = p.custom_rect {
        let clamped = EditCropRect { x: rect.x, y: rect.y, width: rect.width.max(8), height: rect.height.max(8) };
        st.custom_rect = Some(clamped);
        st.auto_region = false;
        st.size_px = clamped.width.max(clamped.height).clamp(8, 2048);
    }
    if let Some(v) = p.strength {
        st.strength = v.min(200);
    }
    if let Some(v) = p.show_region {
        st.show_region = v;
    }
    if let Some(v) = p.gpu_preview {
        st.gpu_preview = v;
    }
}

fn cmd_gemini_set_params(s: &mut Session, params: &Value) -> Result<Value> {
    let p: SetGeminiParams = parse_params("viewer.gemini.setParams", params)?;
    let st = s.slot_mut::<GeminiWatermarkState>()?;
    apply_enum_params(st, &p)?;
    apply_scalar_params(st, &p);
    st.saved = false;
    st.preview_baked = false;
    Ok(json!({
        "enabled": st.enabled,
        "size_preset": st.size_preset.as_str(),
        "strength": st.strength,
        "mode": st.mode.as_str(),
    }))
}

fn cmd_gemini_reset(s: &mut Session, _: &Value) -> Result<Value> {
    *s.slot_mut::<GeminiWatermarkState>()? = GeminiWatermarkState::default();
    crate::extra_tools::sync_extra_tool_activation(s);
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
    let custom_path = p.path.filter(|raw| !raw.trim().is_empty()).map(PathBuf::from);
    let is_overwrite = custom_path.is_none();
    let out_path = custom_path.unwrap_or(src_path);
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

    if let Ok(st) = s.slot_mut::<GeminiWatermarkState>() {
        st.saved = true;
    }
    if is_overwrite && fmt != "pdf" {
        if let Ok(v) = s.slot_mut::<ViewerState>() {
            v.playlist_epoch = v.playlist_epoch.saturating_add(1);
            v.just_saved_tool = Some(crate::state::ExtraToolKind::GeminiLogoRemover);
        }
        let _ = crate::handlers::cmd_open_file(s, &json!({ "path": out_path.to_string_lossy() }));
    }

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

    use photon_image_viewer_engine_core::registry::Install;

    use super::*;
    use crate::state::LoadedImage;

    #[test]
    fn gemini_params_are_undoable() -> Result<()> {
        let mut install = Install::new();
        photon_image_viewer_engine_ui::register(&mut install);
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
            json!({
                "enabled": true,
                "size_preset": "banana3",
                "auto_detect": false,
                "force": true,
                "logo_value": 240,
                "alpha_scale_pct": 120,
                "offset_x": -10,
                "offset_y": 12,
                "passes": 2,
                "mode": "inpaint",
                "strength": 85
            }),
        ))?;
        let st = s.slot::<GeminiWatermarkState>()?;
        assert!(st.enabled);
        assert_eq!(st.size_preset, GeminiSizeKind::Banana3);
        assert!(!st.auto_detect);
        assert!(st.force);
        assert_eq!(st.logo_value, 240);
        assert_eq!(st.alpha_scale_pct, 120);
        assert_eq!((st.offset_x, st.offset_y), (-10, 12));
        assert_eq!(st.passes, 2);
        assert_eq!(st.strength, 85);

        s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
        let undone = s.slot::<GeminiWatermarkState>()?;
        assert!(!undone.enabled);
        assert_eq!(undone.size_preset, GeminiSizeKind::Auto);
        assert!(undone.auto_detect);
        assert!(!undone.force);
        assert_eq!(undone.logo_value, 255);
        assert_eq!(undone.alpha_scale_pct, 100);
        assert_eq!((undone.offset_x, undone.offset_y), (0, 0));
        assert_eq!(undone.passes, 1);
        assert_eq!(undone.strength, 100);
        Ok(())
    }
}
