//! Undoable non-destructive Color Adjustments tool state & commands (`L2`, zero GUI).

use std::fs;
use std::path::{Path, PathBuf};

use photon_image_viewer_codecs::{ColorAdjustParams, adjust_color_and_encode_rgba};
use photon_image_viewer_engine_core::registry::{CommandSpec, Table, parse_params};
use photon_image_viewer_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_image_viewer_engine_ui::UiState;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::state::ViewerState;

/// Fixed in-app Color Adjustments presets (not persisted as user files).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorAdjustPreset {
    #[default]
    Original,
    Bright,
    HighContrast,
    Muted,
    Vivid,
    Warm,
    Cool,
    BlackAndWhite,
}

impl ColorAdjustPreset {
    pub const ALL: &'static [Self] = &[
        Self::Original,
        Self::Bright,
        Self::HighContrast,
        Self::Muted,
        Self::Vivid,
        Self::Warm,
        Self::Cool,
        Self::BlackAndWhite,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Bright => "bright",
            Self::HighContrast => "high_contrast",
            Self::Muted => "muted",
            Self::Vivid => "vivid",
            Self::Warm => "warm",
            Self::Cool => "cool",
            Self::BlackAndWhite => "black_and_white",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Original => "viewer.color_adjust.preset.original",
            Self::Bright => "viewer.color_adjust.preset.bright",
            Self::HighContrast => "viewer.color_adjust.preset.high_contrast",
            Self::Muted => "viewer.color_adjust.preset.muted",
            Self::Vivid => "viewer.color_adjust.preset.vivid",
            Self::Warm => "viewer.color_adjust.preset.warm",
            Self::Cool => "viewer.color_adjust.preset.cool",
            Self::BlackAndWhite => "viewer.color_adjust.preset.bw",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "original" => Some(Self::Original),
            "bright" => Some(Self::Bright),
            "high_contrast" | "highcontrast" => Some(Self::HighContrast),
            "muted" => Some(Self::Muted),
            "vivid" => Some(Self::Vivid),
            "warm" => Some(Self::Warm),
            "cool" => Some(Self::Cool),
            "black_and_white" | "bw" => Some(Self::BlackAndWhite),
            _ => None,
        }
    }

    pub const fn params(self) -> ColorAdjustParams {
        let zero = ColorAdjustParams {
            exposure: 0,
            brightness: 0,
            contrast: 0,
            gamma: 0,
            highlights: 0,
            shadows: 0,
            hue: 0,
            saturation: 0,
            value: 0,
            vibrance: 0,
            temperature: 0,
            tint: 0,
        };
        match self {
            Self::Original => zero,
            Self::Bright => ColorAdjustParams { brightness: 20, contrast: 5, saturation: 5, ..zero },
            Self::HighContrast => ColorAdjustParams { contrast: 30, ..zero },
            Self::Muted => ColorAdjustParams { contrast: -5, saturation: -35, ..zero },
            Self::Vivid => ColorAdjustParams { contrast: 10, saturation: 35, vibrance: 20, ..zero },
            Self::Warm => ColorAdjustParams { temperature: 25, vibrance: 10, ..zero },
            Self::Cool => ColorAdjustParams { temperature: -25, contrast: 5, ..zero },
            Self::BlackAndWhite => ColorAdjustParams { contrast: 15, saturation: -100, ..zero },
        }
    }
}

/// Undoable state slot for the Color Adjustments Extra Tool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorAdjustState {
    pub enabled: bool,
    pub saved: bool,
    pub preview_baked: bool,
    pub exposure: i16,
    pub brightness: i16,
    pub contrast: i16,
    pub gamma: i16,
    pub highlights: i16,
    pub shadows: i16,
    pub hue: i16,
    pub saturation: i16,
    pub value: i16,
    pub vibrance: i16,
    pub temperature: i16,
    pub tint: i16,
}

impl ColorAdjustState {
    pub const fn to_params(&self) -> ColorAdjustParams {
        ColorAdjustParams {
            exposure: self.exposure,
            brightness: self.brightness,
            contrast: self.contrast,
            gamma: self.gamma,
            highlights: self.highlights,
            shadows: self.shadows,
            hue: self.hue,
            saturation: self.saturation,
            value: self.value,
            vibrance: self.vibrance,
            temperature: self.temperature,
            tint: self.tint,
        }
    }

    pub const fn params(&self) -> ColorAdjustParams {
        self.to_params()
    }

    pub const fn is_modified(&self) -> bool {
        self.enabled
            && !self.saved
            && (self.exposure != 0
                || self.brightness != 0
                || self.contrast != 0
                || self.gamma != 0
                || self.highlights != 0
                || self.shadows != 0
                || self.hue != 0
                || self.saturation != 0
                || self.value != 0
                || self.vibrance != 0
                || self.temperature != 0
                || self.tint != 0)
    }

    pub fn matching_preset(&self) -> Option<ColorAdjustPreset> {
        let current = self.to_params();
        ColorAdjustPreset::ALL.iter().copied().find(|p| p.params() == current)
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

pub fn color_adjust_table() -> Table {
    ("engine-viewer-color-adjust", || {
        vec![
            CommandSpec {
                id: "viewer.colorAdjust.setParams",
                label: "Set Color Adjust Params",
                summary: "Update brightness, contrast, saturation, or enabled state (undoable)",
                params_schema: json!({
                    "type": "object",
                    "properties": {
                        "enabled": { "type": "boolean" },
                        "exposure": { "type": "integer", "minimum": -100, "maximum": 100 },
                        "brightness": { "type": "integer", "minimum": -100, "maximum": 100 },
                        "contrast": { "type": "integer", "minimum": -100, "maximum": 100 },
                        "gamma": { "type": "integer", "minimum": -100, "maximum": 100 },
                        "highlights": { "type": "integer", "minimum": -100, "maximum": 100 },
                        "shadows": { "type": "integer", "minimum": -100, "maximum": 100 },
                        "hue": { "type": "integer", "minimum": -180, "maximum": 180 },
                        "saturation": { "type": "integer", "minimum": -100, "maximum": 100 },
                        "value": { "type": "integer", "minimum": -100, "maximum": 100 },
                        "vibrance": { "type": "integer", "minimum": -100, "maximum": 100 },
                        "temperature": { "type": "integer", "minimum": -100, "maximum": 100 },
                        "tint": { "type": "integer", "minimum": -100, "maximum": 100 }
                    }
                }),
                enabled: has_image,
                run: cmd_set_params,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.colorAdjust.applyPreset",
                label: "Apply Color Preset",
                summary: "Apply a fixed in-app color adjustment preset (undoable)",
                params_schema: json!({
                    "type": "object",
                    "required": ["preset"],
                    "properties": {
                        "preset": {
                            "type": "string",
                            "enum": ["original", "bright", "high_contrast", "muted", "vivid", "warm", "cool", "black_and_white"]
                        }
                    }
                }),
                enabled: has_image,
                run: cmd_apply_preset,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.colorAdjust.reset",
                label: "Reset Color Adjustments",
                summary: "Reset brightness, contrast, and saturation to 0 (undoable)",
                params_schema: json!({ "type": "object" }),
                enabled: has_image,
                run: cmd_reset,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.colorAdjust.saveCopy",
                label: "Save Color-Adjusted Copy",
                summary: "Apply color adjustments at full resolution and save to a new path",
                params_schema: json!({
                    "type": "object",
                    "required": ["path"],
                    "properties": {
                        "path": { "type": "string" },
                        "quality": { "type": "integer", "minimum": 1, "maximum": 100 }
                    }
                }),
                enabled: has_image,
                run: cmd_save_copy,
                journal: true,
                undoable: false,
            },
            CommandSpec {
                id: "viewer.colorAdjust.saveOverwrite",
                label: "Save Color-Adjusted Image",
                summary: "Apply color adjustments at full resolution and overwrite the active image",
                params_schema: json!({
                    "type": "object",
                    "properties": {
                        "quality": { "type": "integer", "minimum": 1, "maximum": 100 }
                    }
                }),
                enabled: has_image,
                run: cmd_save_overwrite,
                journal: true,
                undoable: false,
            },
        ]
    })
}

fn cmd_set_params(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize, Default)]
    struct P {
        enabled: Option<bool>,
        exposure: Option<i16>,
        brightness: Option<i16>,
        contrast: Option<i16>,
        gamma: Option<i16>,
        highlights: Option<i16>,
        shadows: Option<i16>,
        hue: Option<i16>,
        saturation: Option<i16>,
        value: Option<i16>,
        vibrance: Option<i16>,
        temperature: Option<i16>,
        tint: Option<i16>,
    }
    let p: P = parse_params("viewer.colorAdjust.setParams", params)?;
    let st = s.slot_mut::<ColorAdjustState>()?;
    if let Some(v) = p.enabled {
        st.enabled = v;
    }
    apply_clamped_i16(&mut st.exposure, p.exposure, -100, 100);
    apply_clamped_i16(&mut st.brightness, p.brightness, -100, 100);
    apply_clamped_i16(&mut st.contrast, p.contrast, -100, 100);
    apply_clamped_i16(&mut st.gamma, p.gamma, -100, 100);
    apply_clamped_i16(&mut st.highlights, p.highlights, -100, 100);
    apply_clamped_i16(&mut st.shadows, p.shadows, -100, 100);
    apply_clamped_i16(&mut st.hue, p.hue, -180, 180);
    apply_clamped_i16(&mut st.saturation, p.saturation, -100, 100);
    apply_clamped_i16(&mut st.value, p.value, -100, 100);
    apply_clamped_i16(&mut st.vibrance, p.vibrance, -100, 100);
    apply_clamped_i16(&mut st.temperature, p.temperature, -100, 100);
    apply_clamped_i16(&mut st.tint, p.tint, -100, 100);
    st.saved = false;
    st.preview_baked = false;
    Ok(serde_json::to_value(*st).unwrap_or(Value::Null))
}

fn apply_clamped_i16(dst: &mut i16, src: Option<i16>, min: i16, max: i16) {
    if let Some(v) = src {
        *dst = v.clamp(min, max);
    }
}

fn cmd_apply_preset(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        preset: String,
    }
    let p: P = parse_params("viewer.colorAdjust.applyPreset", params)?;
    let preset = ColorAdjustPreset::from_id(&p.preset).ok_or_else(|| EngineError::InvalidParams {
        command: "viewer.colorAdjust.applyPreset".to_string(),
        message: format!("unknown color adjust preset `{}`", p.preset),
    })?;
    let q = preset.params();
    let st = s.slot_mut::<ColorAdjustState>()?;
    st.exposure = q.exposure;
    st.brightness = q.brightness;
    st.contrast = q.contrast;
    st.gamma = q.gamma;
    st.highlights = q.highlights;
    st.shadows = q.shadows;
    st.hue = q.hue;
    st.saturation = q.saturation;
    st.value = q.value;
    st.vibrance = q.vibrance;
    st.temperature = q.temperature;
    st.tint = q.tint;
    st.saved = false;
    st.preview_baked = false;
    Ok(serde_json::to_value(*st).unwrap_or(Value::Null))
}

fn cmd_reset(s: &mut Session, _: &Value) -> Result<Value> {
    let enabled = s.slot::<ColorAdjustState>()?.enabled;
    let st = s.slot_mut::<ColorAdjustState>()?;
    *st = ColorAdjustState { enabled, ..ColorAdjustState::default() };
    Ok(serde_json::to_value(*st).unwrap_or(Value::Null))
}

fn cmd_save_copy(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        path: String,
        #[serde(default = "default_quality")]
        quality: u8,
    }
    let p: P = parse_params("viewer.colorAdjust.saveCopy", params)?;
    if p.path.trim().is_empty() {
        return Err(EngineError::InvalidParams {
            command: "viewer.colorAdjust.saveCopy".to_string(),
            message: "path must not be empty".to_string(),
        });
    }
    save_color_adjusted(s, Some(PathBuf::from(p.path)), p.quality)
}

fn cmd_save_overwrite(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize, Default)]
    struct P {
        #[serde(default = "default_quality")]
        quality: u8,
    }
    let p: P = parse_params("viewer.colorAdjust.saveOverwrite", params)?;
    save_color_adjusted(s, None, p.quality)
}

fn save_color_adjusted(s: &mut Session, custom_path: Option<PathBuf>, quality: u8) -> Result<Value> {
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
    let ca_params = s.slot::<ColorAdjustState>()?.to_params();
    let is_overwrite = custom_path.is_none();
    let out_path = custom_path.unwrap_or(src_path);
    let fmt = format_from_path(&out_path);
    let quality = quality.clamp(1, 100);
    let (out_w, out_h, bytes) = adjust_color_and_encode_rgba(w, h, rgba, &ca_params, fmt, quality)?;
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| EngineError::Failed(format!("failed to create directory `{}`: {e}", parent.display())))?;
    }
    fs::write(&out_path, &bytes)
        .map_err(|e| EngineError::Failed(format!("failed to write `{}`: {e}", out_path.display())))?;

    if let Ok(st) = s.slot_mut::<ColorAdjustState>() {
        st.saved = true;
    }
    if is_overwrite && fmt != "pdf" {
        if let Ok(v) = s.slot_mut::<ViewerState>() {
            v.playlist_epoch = v.playlist_epoch.saturating_add(1);
            v.just_saved_tool = Some(crate::state::ExtraToolKind::ColorAdjustments);
        }
        let _ = crate::handlers::cmd_open_file(s, &json!({ "path": out_path.to_string_lossy() }));
    }

    let msg = {
        let ui = s.slot::<UiState>()?;
        let name = out_path.file_name().and_then(|n| n.to_str()).unwrap_or("image");
        ui.tr("viewer.color_adjust.saved").replace("{file}", name)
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
    use std::sync::atomic::{AtomicU64, Ordering};

    use photon_image_viewer_codecs::save_rgba8_png;
    use photon_image_viewer_engine_core::registry::Install;

    use super::*;
    use crate::state::LoadedImage;

    static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(1);

    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn make_session() -> Session {
        let mut install = Install::new();
        photon_image_viewer_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        if let Ok(v) = s.slot_mut::<ViewerState>() {
            v.image = Some(LoadedImage {
                path: PathBuf::from("sample.png"),
                name: "sample.png".to_string(),
                mime_type: "image/png".to_string(),
                width: 4,
                height: 4,
                overview_width: 4,
                overview_height: 4,
                rgba8: Arc::new([100, 120, 140, 255].repeat(16)),
                pyramid: None,
                generation: 1,
            });
        }
        s
    }

    #[test]
    fn params_presets_reset_and_undo_redo() -> Result<()> {
        let mut s = make_session();
        assert_eq!(*s.slot::<ColorAdjustState>()?, ColorAdjustState::default());

        s.execute(CommandInvocation::new(
            "viewer.colorAdjust.setParams",
            json!({ "enabled": true, "brightness": 150, "contrast": -25, "saturation": 40 }),
        ))?;
        let st = *s.slot::<ColorAdjustState>()?;
        assert!(st.enabled);
        assert_eq!(st.brightness, 100);
        assert_eq!(st.contrast, -25);
        assert_eq!(st.saturation, 40);
        assert!(st.is_modified());

        s.execute(CommandInvocation::new("viewer.colorAdjust.applyPreset", json!({ "preset": "vivid" })))?;
        let st = *s.slot::<ColorAdjustState>()?;
        assert_eq!(st.to_params(), ColorAdjustPreset::Vivid.params());
        assert_eq!(st.matching_preset(), Some(ColorAdjustPreset::Vivid));

        s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
        assert_eq!(s.slot::<ColorAdjustState>()?.brightness, 100);

        s.execute(CommandInvocation::new("engine.history.redo", json!({})))?;
        assert_eq!(s.slot::<ColorAdjustState>()?.saturation, 35);

        s.execute(CommandInvocation::new("viewer.colorAdjust.reset", json!({})))?;
        let st = *s.slot::<ColorAdjustState>()?;
        assert!(st.enabled);
        assert_eq!(st.to_params(), ColorAdjustParams::default());
        assert!(!st.is_modified());
        Ok(())
    }

    #[test]
    fn save_copy_and_save_overwrite_update_disk_and_state() -> Result<()> {
        let id = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
        let dir = TempDir(std::env::temp_dir().join(format!("koga-color-adjust-{}-{id}", std::process::id())));
        fs::create_dir_all(&dir.0).map_err(|e| EngineError::Failed(e.to_string()))?;
        let src_path = dir.0.join("src.png");
        let copy_path = dir.0.join("copy.png");
        let rgba = [80, 100, 120, 255].repeat(4);
        save_rgba8_png(&src_path, 2, 2, &rgba)?;

        let mut install = Install::new();
        photon_image_viewer_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        s.execute(CommandInvocation::new("viewer.openFile", json!({ "path": src_path.to_string_lossy() })))?;
        s.execute(CommandInvocation::new("viewer.extraTools.toggle", json!({})))?;
        s.execute(CommandInvocation::new("viewer.extraTools.select", json!({ "tool": "color_adjustments" })))?;
        s.execute(CommandInvocation::new("viewer.colorAdjust.setParams", json!({ "brightness": 25 })))?;

        s.execute(CommandInvocation::new(
            "viewer.colorAdjust.saveCopy",
            json!({ "path": copy_path.to_string_lossy() }),
        ))?;
        assert!(copy_path.exists());
        assert!(s.slot::<ColorAdjustState>()?.saved);

        s.execute(CommandInvocation::new("viewer.colorAdjust.setParams", json!({ "brightness": 30 })))?;
        assert!(!s.slot::<ColorAdjustState>()?.saved);
        s.execute(CommandInvocation::new("viewer.colorAdjust.saveOverwrite", json!({})))?;
        let st = *s.slot::<ColorAdjustState>()?;
        assert!(st.saved);
        assert!(st.preview_baked);
        Ok(())
    }
}
