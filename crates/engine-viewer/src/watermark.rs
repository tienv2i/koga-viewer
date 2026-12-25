//! Undoable non-destructive Multi-Region Watermark Remover state and commands (`L2`, zero GUI).

use std::fs;
use std::path::{Path, PathBuf};

use photon_image_viewer_codecs::{
    EditCropRect, WatermarkMethod, WatermarkRegion, WatermarkRemoveParams, WatermarkShape, clamp_crop_rect,
    remove_watermarks_and_encode,
};
use photon_image_viewer_engine_core::registry::{CommandSpec, Table, parse_params};
use photon_image_viewer_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_image_viewer_engine_ui::UiState;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::state::ViewerState;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatermarkShapeKind {
    #[default]
    Rectangle,
    Ellipse,
}

impl WatermarkShapeKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rectangle => "rectangle",
            Self::Ellipse => "ellipse",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "rectangle" | "rect" => Some(Self::Rectangle),
            "ellipse" | "oval" => Some(Self::Ellipse),
            _ => None,
        }
    }

    pub const fn to_codec(self) -> WatermarkShape {
        match self {
            Self::Rectangle => WatermarkShape::Rectangle,
            Self::Ellipse => WatermarkShape::Ellipse,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatermarkMethodKind {
    #[default]
    SmartInpaint,
    AutoDetect,
    ClonePatch,
    AiInpaint,
}

impl WatermarkMethodKind {
    pub const ALL: &'static [Self] = &[Self::SmartInpaint, Self::AutoDetect, Self::ClonePatch, Self::AiInpaint];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SmartInpaint => "smart_inpaint",
            Self::AutoDetect => "auto_detect",
            Self::ClonePatch => "clone_patch",
            Self::AiInpaint => "ai_inpaint",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "smart_inpaint" | "inpaint" => Some(Self::SmartInpaint),
            "auto_detect" | "auto" => Some(Self::AutoDetect),
            "clone_patch" | "clone" => Some(Self::ClonePatch),
            "ai_inpaint" | "ai" | "lama" => Some(Self::AiInpaint),
            _ => None,
        }
    }

    pub const fn to_codec(self) -> WatermarkMethod {
        match self {
            Self::SmartInpaint => WatermarkMethod::SmartInpaint,
            Self::AutoDetect => WatermarkMethod::AutoDetect,
            Self::ClonePatch => WatermarkMethod::ClonePatch,
            Self::AiInpaint => WatermarkMethod::AiInpaint,
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::SmartInpaint => "viewer.wm.method.inpaint",
            Self::AutoDetect => "viewer.wm.method.auto",
            Self::ClonePatch => "viewer.wm.method.clone",
            Self::AiInpaint => "viewer.wm.method.ai",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatermarkRegionSpec {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub shape: WatermarkShapeKind,
}

impl From<WatermarkRegionSpec> for WatermarkRegion {
    fn from(r: WatermarkRegionSpec) -> Self {
        Self { x: r.x, y: r.y, width: r.width, height: r.height, shape: r.shape.to_codec() }
    }
}

/// Undoable non-destructive Watermark Remover state stored in its own `engine-core` slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatermarkState {
    pub enabled: bool,
    pub regions: Vec<WatermarkRegionSpec>,
    pub selected_index: Option<usize>,
    pub method: WatermarkMethodKind,
    pub strength: u8,
    pub feather_px: u8,
    pub sensitivity: u8,
    pub show_boxes: bool,
    #[serde(skip)]
    pub saved: bool,
    #[serde(skip)]
    pub preview_baked: bool,
}

impl Default for WatermarkState {
    fn default() -> Self {
        Self {
            enabled: false,
            regions: Vec::new(),
            selected_index: None,
            method: WatermarkMethodKind::SmartInpaint,
            strength: 100,
            feather_px: 4,
            sensitivity: 55,
            show_boxes: true,
            saved: false,
            preview_baked: false,
        }
    }
}

impl WatermarkState {
    pub fn has_custom_params(&self) -> bool {
        let def = Self::default();
        !self.regions.is_empty()
            || self.method != def.method
            || self.strength != def.strength
            || self.feather_px != def.feather_px
            || self.sensitivity != def.sensitivity
            || self.show_boxes != def.show_boxes
    }

    pub fn to_params(&self) -> WatermarkRemoveParams {
        WatermarkRemoveParams {
            regions: self.regions.iter().copied().map(WatermarkRegion::from).collect(),
            method: self.method.to_codec(),
            strength: self.strength,
            feather_px: self.feather_px,
            sensitivity: self.sensitivity,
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

pub fn watermark_table() -> Table {
    ("viewer.watermark", || {
        vec![
            CommandSpec {
                id: "viewer.watermark.setParams",
                label: "Configure Watermark Remover",
                summary: "Update non-destructive Watermark Remover parameters (undoable)",
                params_schema: json!({ "type": "object" }),
                enabled: has_image,
                run: cmd_wm_set_params,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.watermark.addRegion",
                label: "Add Watermark Region",
                summary: "Add a new watermark removal region box (undoable)",
                params_schema: json!({ "type": "object" }),
                enabled: has_image,
                run: cmd_wm_add_region,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.watermark.updateRegion",
                label: "Update Watermark Region",
                summary: "Update coordinates, size, or shape of a watermark region (undoable)",
                params_schema: json!({ "type": "object", "required": ["index"] }),
                enabled: has_image,
                run: cmd_wm_update_region,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.watermark.removeRegion",
                label: "Remove Watermark Region",
                summary: "Delete one watermark region by index (undoable)",
                params_schema: json!({ "type": "object", "required": ["index"] }),
                enabled: has_image,
                run: cmd_wm_remove_region,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.watermark.clearRegions",
                label: "Clear Watermark Regions",
                summary: "Remove all watermark regions (undoable)",
                params_schema: json!({ "type": "object" }),
                enabled: has_image,
                run: cmd_wm_clear_regions,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.watermark.reset",
                label: "Reset Watermark Remover",
                summary: "Reset Watermark Remover state to defaults (undoable)",
                params_schema: json!({ "type": "object" }),
                enabled: has_image,
                run: cmd_wm_reset,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.watermark.save",
                label: "Save Watermark Removed Image",
                summary: "Apply watermark removal to full-resolution image and save to disk",
                params_schema: json!({
                    "type": "object",
                    "properties": { "path": { "type": "string" }, "quality": { "type": "integer" } }
                }),
                enabled: has_image,
                run: cmd_wm_save,
                journal: true,
                undoable: false,
            },
        ]
    })
}

fn cmd_wm_set_params(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        enabled: Option<bool>,
        selected_index: Option<Option<usize>>,
        method: Option<String>,
        strength: Option<u8>,
        feather_px: Option<u8>,
        sensitivity: Option<u8>,
        show_boxes: Option<bool>,
    }
    let p: P = parse_params("viewer.watermark.setParams", params)?;
    let st = s.slot_mut::<WatermarkState>()?;
    if let Some(v) = p.enabled {
        st.enabled = v;
    }
    if let Some(idx_opt) = p.selected_index {
        st.selected_index = idx_opt.filter(|&i| i < st.regions.len());
    }
    if let Some(raw) = p.method {
        st.method = WatermarkMethodKind::from_id(&raw).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.watermark.setParams".to_string(),
            message: format!("unknown method `{raw}`"),
        })?;
    }
    if let Some(v) = p.strength {
        st.strength = v.min(100);
    }
    if let Some(v) = p.feather_px {
        st.feather_px = v.min(24);
    }
    if let Some(v) = p.sensitivity {
        st.sensitivity = v.clamp(1, 100);
    }
    if let Some(v) = p.show_boxes {
        st.show_boxes = v;
    }
    st.saved = false;
    st.preview_baked = false;
    Ok(json!({ "enabled": st.enabled, "count": st.regions.len() }))
}

fn cmd_wm_add_region(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        x: Option<u32>,
        y: Option<u32>,
        width: Option<u32>,
        height: Option<u32>,
        shape: Option<String>,
    }
    let p: P = parse_params("viewer.watermark.addRegion", params)?;
    let (iw, ih) = {
        let v = s.slot::<ViewerState>()?;
        let img = v.image.as_ref().ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?;
        (img.width.max(1), img.height.max(1))
    };
    let st = s.slot_mut::<WatermarkState>()?;
    let def_w = (iw / 5).clamp(24, iw);
    let def_h = (ih / 10).clamp(16, ih);
    let offset = (st.regions.len() as u32) * 16;
    let raw = EditCropRect {
        x: p.x.unwrap_or_else(|| (iw.saturating_sub(def_w) / 2).saturating_add(offset).min(iw.saturating_sub(def_w))),
        y: p.y.unwrap_or_else(|| (ih.saturating_sub(def_h) / 2).saturating_add(offset).min(ih.saturating_sub(def_h))),
        width: p.width.unwrap_or(def_w),
        height: p.height.unwrap_or(def_h),
    };
    let c = clamp_crop_rect(raw, iw, ih);
    let shape = p.shape.as_deref().and_then(WatermarkShapeKind::from_id).unwrap_or_default();
    st.regions.push(WatermarkRegionSpec { x: c.x, y: c.y, width: c.width, height: c.height, shape });
    let idx = st.regions.len() - 1;
    st.selected_index = Some(idx);
    st.enabled = true;
    st.saved = false;
    st.preview_baked = false;
    Ok(json!({ "index": idx, "count": st.regions.len() }))
}

fn cmd_wm_update_region(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        index: usize,
        x: Option<u32>,
        y: Option<u32>,
        width: Option<u32>,
        height: Option<u32>,
        shape: Option<String>,
    }
    let p: P = parse_params("viewer.watermark.updateRegion", params)?;
    let (iw, ih) = {
        let v = s.slot::<ViewerState>()?;
        let img = v.image.as_ref().ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?;
        (img.width.max(1), img.height.max(1))
    };
    let st = s.slot_mut::<WatermarkState>()?;
    let Some(reg) = st.regions.get_mut(p.index) else {
        return Err(EngineError::InvalidParams {
            command: "viewer.watermark.updateRegion".to_string(),
            message: format!("region index {} out of bounds", p.index),
        });
    };
    let raw = EditCropRect {
        x: p.x.unwrap_or(reg.x),
        y: p.y.unwrap_or(reg.y),
        width: p.width.unwrap_or(reg.width),
        height: p.height.unwrap_or(reg.height),
    };
    let c = clamp_crop_rect(raw, iw, ih);
    reg.x = c.x;
    reg.y = c.y;
    reg.width = c.width;
    reg.height = c.height;
    if let Some(raw_shape) = p.shape {
        reg.shape = WatermarkShapeKind::from_id(&raw_shape).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.watermark.updateRegion".to_string(),
            message: format!("unknown shape `{raw_shape}`"),
        })?;
    }
    st.selected_index = Some(p.index);
    st.saved = false;
    st.preview_baked = false;
    Ok(json!({ "index": p.index, "region": *reg }))
}

fn cmd_wm_remove_region(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        index: usize,
    }
    let p: P = parse_params("viewer.watermark.removeRegion", params)?;
    let st = s.slot_mut::<WatermarkState>()?;
    if p.index >= st.regions.len() {
        return Err(EngineError::InvalidParams {
            command: "viewer.watermark.removeRegion".to_string(),
            message: format!("region index {} out of bounds", p.index),
        });
    }
    st.regions.remove(p.index);
    st.selected_index = if st.regions.is_empty() { None } else { Some(p.index.min(st.regions.len() - 1)) };
    st.saved = false;
    st.preview_baked = false;
    Ok(json!({ "count": st.regions.len() }))
}

fn cmd_wm_clear_regions(s: &mut Session, _: &Value) -> Result<Value> {
    let st = s.slot_mut::<WatermarkState>()?;
    st.regions.clear();
    st.selected_index = None;
    st.saved = false;
    st.preview_baked = false;
    Ok(json!({ "count": 0 }))
}

fn cmd_wm_reset(s: &mut Session, _: &Value) -> Result<Value> {
    *s.slot_mut::<WatermarkState>()? = WatermarkState::default();
    crate::extra_tools::sync_extra_tool_activation(s);
    Ok(json!({ "reset": true }))
}

fn cmd_wm_save(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        path: Option<String>,
        #[serde(default = "default_quality")]
        quality: u8,
    }
    let p: P = parse_params("viewer.watermark.save", params)?;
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
    let wm_params = s.slot::<WatermarkState>()?.to_params();
    let custom_path = p.path.filter(|raw| !raw.trim().is_empty()).map(PathBuf::from);
    let is_overwrite = custom_path.is_none();
    let out_path = custom_path.unwrap_or(src_path);
    let fmt = format_from_path(&out_path);
    let quality = p.quality.clamp(1, 100);
    let (out_w, out_h, bytes) = remove_watermarks_and_encode(w, h, rgba, &wm_params, fmt, quality)?;
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| EngineError::Failed(format!("failed to create directory `{}`: {e}", parent.display())))?;
    }
    fs::write(&out_path, &bytes)
        .map_err(|e| EngineError::Failed(format!("failed to write `{}`: {e}", out_path.display())))?;

    if let Ok(st) = s.slot_mut::<WatermarkState>() {
        st.saved = true;
    }
    if is_overwrite && fmt != "pdf" {
        if let Ok(v) = s.slot_mut::<ViewerState>() {
            v.playlist_epoch = v.playlist_epoch.saturating_add(1);
            v.just_saved_tool = Some(crate::state::ExtraToolKind::AiWatermarkRemover);
        }
        let _ = crate::handlers::cmd_open_file(s, &json!({ "path": out_path.to_string_lossy() }));
    }

    let msg = {
        let ui = s.slot::<UiState>()?;
        let name = out_path.file_name().and_then(|n| n.to_str()).unwrap_or("image");
        ui.tr("viewer.wm.saved").replace("{file}", name)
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
    fn watermark_regions_are_undoable() -> Result<()> {
        let mut install = Install::new();
        photon_image_viewer_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        if let Ok(v) = s.slot_mut::<ViewerState>() {
            v.image = Some(LoadedImage {
                path: PathBuf::from("wm.png"),
                name: "wm.png".to_string(),
                mime_type: "image/png".to_string(),
                width: 400,
                height: 300,
                overview_width: 400,
                overview_height: 300,
                rgba8: Arc::new(vec![100; 400 * 300 * 4]),
                pyramid: None,
                generation: 1,
            });
        }
        s.execute(CommandInvocation::new("viewer.watermark.addRegion", json!({})))?;
        assert_eq!(s.slot::<WatermarkState>()?.regions.len(), 1);
        assert!(s.slot::<WatermarkState>()?.enabled);

        s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
        assert!(s.slot::<WatermarkState>()?.regions.is_empty());
        Ok(())
    }
}
