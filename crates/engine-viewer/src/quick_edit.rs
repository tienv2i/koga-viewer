//! Undoable non-destructive Quick Edit state and commands (`L2`, zero GUI).

use std::fs;
use std::path::PathBuf;

use photon_image_viewer_codecs::{
    Anchor9, EditCropRect, PadFill, PadMargins, QuickEditPipeline, ResampleFilter, ResizeFitMode,
    apply_quick_edit_and_encode, clamp_crop_rect, compute_output_dimensions, rotated_dimensions,
};
use photon_image_viewer_engine_core::registry::{CommandSpec, Table, parse_params};
use photon_image_viewer_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_image_viewer_engine_ui::UiState;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::state::ViewerState;

/// Active sub-tab inside the Quick Edit sidebar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickEditTab {
    #[default]
    Transform,
    Crop,
    Resize,
}

/// Serializable crop rectangle in post-rotate/flip pixel coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CropSpec {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl From<CropSpec> for EditCropRect {
    fn from(c: CropSpec) -> Self {
        Self { x: c.x, y: c.y, width: c.width, height: c.height }
    }
}

/// Serializable resize & padding fit mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditFitMode {
    #[default]
    Scale,
    FitPad,
    AddPad,
}

impl EditFitMode {
    pub const ALL: &'static [Self] = &[Self::Scale, Self::FitPad, Self::AddPad];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scale => "scale",
            Self::FitPad => "fit_pad",
            Self::AddPad => "add_pad",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "scale" => Some(Self::Scale),
            "fit_pad" | "fitpad" | "contain" => Some(Self::FitPad),
            "add_pad" | "addpad" | "margin" => Some(Self::AddPad),
            _ => None,
        }
    }

    pub const fn to_codec(self) -> ResizeFitMode {
        match self {
            Self::Scale => ResizeFitMode::Scale,
            Self::FitPad => ResizeFitMode::FitPad,
            Self::AddPad => ResizeFitMode::AddPad,
        }
    }
}

/// Serializable 9-point placement anchor for `FitPad`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditAnchor9 {
    TopLeft,
    TopCenter,
    TopRight,
    MiddleLeft,
    #[default]
    Center,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl EditAnchor9 {
    pub const ALL: &'static [Self] = &[
        Self::TopLeft,
        Self::TopCenter,
        Self::TopRight,
        Self::MiddleLeft,
        Self::Center,
        Self::MiddleRight,
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TopLeft => "top_left",
            Self::TopCenter => "top_center",
            Self::TopRight => "top_right",
            Self::MiddleLeft => "middle_left",
            Self::Center => "center",
            Self::MiddleRight => "middle_right",
            Self::BottomLeft => "bottom_left",
            Self::BottomCenter => "bottom_center",
            Self::BottomRight => "bottom_right",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "top_left" => Some(Self::TopLeft),
            "top_center" => Some(Self::TopCenter),
            "top_right" => Some(Self::TopRight),
            "middle_left" => Some(Self::MiddleLeft),
            "center" => Some(Self::Center),
            "middle_right" => Some(Self::MiddleRight),
            "bottom_left" => Some(Self::BottomLeft),
            "bottom_center" => Some(Self::BottomCenter),
            "bottom_right" => Some(Self::BottomRight),
            _ => None,
        }
    }

    pub const fn to_codec(self) -> Anchor9 {
        match self {
            Self::TopLeft => Anchor9::TopLeft,
            Self::TopCenter => Anchor9::TopCenter,
            Self::TopRight => Anchor9::TopRight,
            Self::MiddleLeft => Anchor9::MiddleLeft,
            Self::Center => Anchor9::Center,
            Self::MiddleRight => Anchor9::MiddleRight,
            Self::BottomLeft => Anchor9::BottomLeft,
            Self::BottomCenter => Anchor9::BottomCenter,
            Self::BottomRight => Anchor9::BottomRight,
        }
    }
}

/// Serializable resampling filter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditResampleFilter {
    #[default]
    Lanczos3,
    Triangle,
    Nearest,
}

impl EditResampleFilter {
    pub const ALL: &'static [Self] = &[Self::Lanczos3, Self::Triangle, Self::Nearest];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lanczos3 => "lanczos3",
            Self::Triangle => "triangle",
            Self::Nearest => "nearest",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "lanczos3" => Some(Self::Lanczos3),
            "triangle" | "bilinear" => Some(Self::Triangle),
            "nearest" => Some(Self::Nearest),
            _ => None,
        }
    }

    pub const fn to_codec(self) -> ResampleFilter {
        match self {
            Self::Lanczos3 => ResampleFilter::Lanczos3,
            Self::Triangle => ResampleFilter::Triangle,
            Self::Nearest => ResampleFilter::Nearest,
        }
    }
}

/// Undoable non-destructive Quick Edit recipe stored in its own `engine-core` slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickEditState {
    pub quarter_turns: u8,
    pub flip_h: bool,
    pub flip_v: bool,
    pub crop: Option<CropSpec>,
    pub resize_width: Option<u32>,
    pub resize_height: Option<u32>,
    pub fit_mode: EditFitMode,
    pub anchor: EditAnchor9,
    pub pad_uniform: bool,
    pub pad_top: u32,
    pub pad_right: u32,
    pub pad_bottom: u32,
    pub pad_left: u32,
    pub pad_fill_transparent: bool,
    pub pad_fill_color: [u8; 4],
    pub filter: EditResampleFilter,
}

impl Default for QuickEditState {
    fn default() -> Self {
        Self {
            quarter_turns: 0,
            flip_h: false,
            flip_v: false,
            crop: None,
            resize_width: None,
            resize_height: None,
            fit_mode: EditFitMode::Scale,
            anchor: EditAnchor9::Center,
            pad_uniform: true,
            pad_top: 0,
            pad_right: 0,
            pad_bottom: 0,
            pad_left: 0,
            pad_fill_transparent: true,
            pad_fill_color: [255, 255, 255, 255],
            filter: EditResampleFilter::Lanczos3,
        }
    }
}

impl QuickEditState {
    pub fn to_pipeline(&self) -> QuickEditPipeline {
        QuickEditPipeline {
            quarter_turns: self.quarter_turns % 4,
            flip_h: self.flip_h,
            flip_v: self.flip_v,
            crop: self.crop.map(EditCropRect::from),
            resize_width: self.resize_width,
            resize_height: self.resize_height,
            fit_mode: self.fit_mode.to_codec(),
            anchor: self.anchor.to_codec(),
            pad_margins: PadMargins {
                top: self.pad_top,
                right: self.pad_right,
                bottom: self.pad_bottom,
                left: self.pad_left,
            },
            pad_fill: if self.pad_fill_transparent {
                PadFill::Transparent
            } else {
                PadFill::Solid(self.pad_fill_color)
            },
            filter: self.filter.to_codec(),
        }
    }

    pub fn rotated_dimensions(&self, src_w: u32, src_h: u32) -> (u32, u32) {
        rotated_dimensions(src_w.max(1), src_h.max(1), self.quarter_turns)
    }

    pub fn cropped_dimensions(&self, src_w: u32, src_h: u32) -> (u32, u32) {
        let (rw, rh) = self.rotated_dimensions(src_w, src_h);
        match self.crop {
            Some(c) => {
                let clamped = clamp_crop_rect(c.into(), rw, rh);
                (clamped.width, clamped.height)
            }
            None => (rw, rh),
        }
    }

    pub fn output_dimensions(&self, src_w: u32, src_h: u32) -> (u32, u32) {
        compute_output_dimensions(src_w, src_h, &self.to_pipeline())
    }

    pub fn is_transform_dirty(&self) -> bool {
        !self.quarter_turns.is_multiple_of(4) || self.flip_h || self.flip_v
    }

    pub fn is_crop_dirty(&self, src_w: u32, src_h: u32) -> bool {
        let Some(c) = self.crop else {
            return false;
        };
        let (rw, rh) = self.rotated_dimensions(src_w, src_h);
        c.x > 0 || c.y > 0 || c.width < rw || c.height < rh
    }

    pub fn is_resize_dirty(&self, src_w: u32, src_h: u32) -> bool {
        let (cw, ch) = self.cropped_dimensions(src_w, src_h);
        let size_changed = self.resize_width.is_some_and(|w| w != cw) || self.resize_height.is_some_and(|h| h != ch);
        let pad_active = match self.fit_mode {
            EditFitMode::Scale => false,
            EditFitMode::FitPad => size_changed,
            EditFitMode::AddPad => self.pad_top > 0 || self.pad_right > 0 || self.pad_bottom > 0 || self.pad_left > 0,
        };
        size_changed || pad_active
    }

    pub fn is_dirty(&self, src_w: u32, src_h: u32) -> bool {
        !self.to_pipeline().is_identity(src_w, src_h)
    }
}

fn has_image(s: &Session) -> std::result::Result<(), String> {
    if s.slot::<ViewerState>().ok().is_some_and(|v| v.image.is_some()) {
        Ok(())
    } else {
        Err("no image loaded".to_string())
    }
}

fn format_from_path(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "jpeg",
        "webp" => "webp",
        "bmp" => "bmp",
        "tif" | "tiff" => "tiff",
        "pdf" => "pdf",
        _ => "png",
    }
}

/// Command table for non-destructive Quick Edit operations (`undoable: true`).
pub fn quick_edit_table() -> Table {
    ("viewer.edit", || {
        vec![
            CommandSpec {
                id: "viewer.edit.rotate",
                label: "Quick Edit Rotate",
                summary: "Rotate image in 90-degree increments (non-destructive, undoable)",
                params_schema: json!({
                    "type": "object",
                    "properties": { "delta_quarters": { "type": "integer" } }
                }),
                enabled: has_image,
                run: cmd_edit_rotate,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.edit.flip",
                label: "Quick Edit Flip",
                summary: "Toggle horizontal or vertical flip (non-destructive, undoable)",
                params_schema: json!({
                    "type": "object",
                    "required": ["axis"],
                    "properties": { "axis": { "type": "string", "enum": ["h", "v"] } }
                }),
                enabled: has_image,
                run: cmd_edit_flip,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.edit.setCrop",
                label: "Quick Edit Crop",
                summary: "Set or clear non-destructive crop rectangle (undoable)",
                params_schema: json!({
                    "type": "object",
                    "properties": {
                        "clear": { "type": "boolean" },
                        "x": { "type": "integer" },
                        "y": { "type": "integer" },
                        "width": { "type": "integer" },
                        "height": { "type": "integer" }
                    }
                }),
                enabled: has_image,
                run: cmd_edit_set_crop,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.edit.setResize",
                label: "Quick Edit Resize",
                summary: "Set non-destructive resize dimensions, fit mode, or filter (undoable)",
                params_schema: json!({
                    "type": "object",
                    "properties": {
                        "width": { "type": ["integer", "null"] },
                        "height": { "type": ["integer", "null"] },
                        "fit_mode": { "type": "string" },
                        "filter": { "type": "string" }
                    }
                }),
                enabled: has_image,
                run: cmd_edit_set_resize,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.edit.setPadding",
                label: "Quick Edit Padding",
                summary: "Configure padding margins, anchor, and fill style (undoable)",
                params_schema: json!({
                    "type": "object",
                    "properties": {
                        "uniform": { "type": "boolean" },
                        "top": { "type": "integer" },
                        "right": { "type": "integer" },
                        "bottom": { "type": "integer" },
                        "left": { "type": "integer" },
                        "anchor": { "type": "string" },
                        "transparent": { "type": "boolean" },
                        "color": { "type": "array" }
                    }
                }),
                enabled: has_image,
                run: cmd_edit_set_padding,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.edit.resetSection",
                label: "Reset Quick Edit Section",
                summary: "Reset one Quick Edit section (transform, crop, or resize) (undoable)",
                params_schema: json!({
                    "type": "object",
                    "required": ["section"],
                    "properties": { "section": { "type": "string", "enum": ["transform", "crop", "resize"] } }
                }),
                enabled: has_image,
                run: cmd_edit_reset_section,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.edit.resetAll",
                label: "Reset All Quick Edits",
                summary: "Reset all Quick Edit parameters to identity (undoable)",
                params_schema: json!({ "type": "object" }),
                enabled: has_image,
                run: cmd_edit_reset_all,
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "viewer.edit.save",
                label: "Save Quick Edits",
                summary: "Render full-resolution Quick Edit pipeline and save to disk",
                params_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "quality": { "type": "integer" }
                    }
                }),
                enabled: has_image,
                run: cmd_edit_save,
                journal: true,
                undoable: false,
            },
        ]
    })
}

fn cmd_edit_rotate(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        #[serde(default = "default_one")]
        delta_quarters: i32,
    }
    let p: P = parse_params("viewer.edit.rotate", params)?;
    let (src_w, src_h) = {
        let v = s.slot::<ViewerState>()?;
        let img = v.image.as_ref().ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?;
        (img.width, img.height)
    };
    let edit = s.slot_mut::<QuickEditState>()?;
    let next = (i32::from(edit.quarter_turns) + p.delta_quarters).rem_euclid(4) as u8;
    edit.quarter_turns = next;
    if let Some(c) = edit.crop {
        let (rw, rh) = rotated_dimensions(src_w, src_h, next);
        let clamped = clamp_crop_rect(c.into(), rw, rh);
        edit.crop = Some(CropSpec { x: clamped.x, y: clamped.y, width: clamped.width, height: clamped.height });
    }
    Ok(json!({ "quarter_turns": next }))
}

fn cmd_edit_flip(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        axis: String,
    }
    let p: P = parse_params("viewer.edit.flip", params)?;
    let edit = s.slot_mut::<QuickEditState>()?;
    match p.axis.trim().to_ascii_lowercase().as_str() {
        "h" | "horizontal" => edit.flip_h = !edit.flip_h,
        "v" | "vertical" => edit.flip_v = !edit.flip_v,
        other => {
            return Err(EngineError::InvalidParams {
                command: "viewer.edit.flip".to_string(),
                message: format!("unknown flip axis `{other}`"),
            });
        }
    }
    Ok(json!({ "flip_h": edit.flip_h, "flip_v": edit.flip_v }))
}

fn cmd_edit_set_crop(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        #[serde(default)]
        clear: bool,
        x: Option<u32>,
        y: Option<u32>,
        width: Option<u32>,
        height: Option<u32>,
    }
    let p: P = parse_params("viewer.edit.setCrop", params)?;
    let (src_w, src_h) = {
        let v = s.slot::<ViewerState>()?;
        let img = v.image.as_ref().ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?;
        (img.width, img.height)
    };
    let edit = s.slot_mut::<QuickEditState>()?;
    if p.clear {
        edit.crop = None;
        return Ok(json!({ "crop": null }));
    }
    let (rw, rh) = edit.rotated_dimensions(src_w, src_h);
    let prev = edit.crop.unwrap_or(CropSpec { x: 0, y: 0, width: rw, height: rh });
    let next = EditCropRect {
        x: p.x.unwrap_or(prev.x),
        y: p.y.unwrap_or(prev.y),
        width: p.width.unwrap_or(prev.width),
        height: p.height.unwrap_or(prev.height),
    };
    let clamped = clamp_crop_rect(next, rw, rh);
    let spec = CropSpec { x: clamped.x, y: clamped.y, width: clamped.width, height: clamped.height };
    edit.crop = Some(spec);
    Ok(json!({ "crop": spec }))
}

fn cmd_edit_set_resize(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        #[serde(default)]
        width: Option<Option<u32>>,
        #[serde(default)]
        height: Option<Option<u32>>,
        fit_mode: Option<String>,
        filter: Option<String>,
    }
    let p: P = parse_params("viewer.edit.setResize", params)?;
    let edit = s.slot_mut::<QuickEditState>()?;
    if let Some(w) = p.width {
        edit.resize_width = w.map(|v| v.clamp(1, 32768));
    }
    if let Some(h) = p.height {
        edit.resize_height = h.map(|v| v.clamp(1, 32768));
    }
    if let Some(mode_raw) = p.fit_mode {
        edit.fit_mode = EditFitMode::from_id(&mode_raw).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.edit.setResize".to_string(),
            message: format!("unknown fit_mode `{mode_raw}`"),
        })?;
    }
    if let Some(filter_raw) = p.filter {
        edit.filter = EditResampleFilter::from_id(&filter_raw).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.edit.setResize".to_string(),
            message: format!("unknown filter `{filter_raw}`"),
        })?;
    }
    Ok(json!({
        "width": edit.resize_width,
        "height": edit.resize_height,
        "fit_mode": edit.fit_mode.as_str(),
        "filter": edit.filter.as_str(),
    }))
}

fn cmd_edit_set_padding(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        uniform: Option<bool>,
        top: Option<u32>,
        right: Option<u32>,
        bottom: Option<u32>,
        left: Option<u32>,
        anchor: Option<String>,
        transparent: Option<bool>,
        color: Option<[u8; 4]>,
    }
    let p: P = parse_params("viewer.edit.setPadding", params)?;
    let edit = s.slot_mut::<QuickEditState>()?;
    if let Some(u) = p.uniform {
        edit.pad_uniform = u;
    }
    if let Some(t) = p.top {
        let v = t.min(8192);
        edit.pad_top = v;
        if edit.pad_uniform {
            edit.pad_right = v;
            edit.pad_bottom = v;
            edit.pad_left = v;
        }
    }
    if !edit.pad_uniform {
        if let Some(r) = p.right {
            edit.pad_right = r.min(8192);
        }
        if let Some(b) = p.bottom {
            edit.pad_bottom = b.min(8192);
        }
        if let Some(l) = p.left {
            edit.pad_left = l.min(8192);
        }
    }
    if let Some(a_raw) = p.anchor {
        edit.anchor = EditAnchor9::from_id(&a_raw).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.edit.setPadding".to_string(),
            message: format!("unknown anchor `{a_raw}`"),
        })?;
    }
    if let Some(tr) = p.transparent {
        edit.pad_fill_transparent = tr;
    }
    if let Some(c) = p.color {
        edit.pad_fill_color = c;
    }
    Ok(json!({
        "uniform": edit.pad_uniform,
        "margins": [edit.pad_top, edit.pad_right, edit.pad_bottom, edit.pad_left],
        "anchor": edit.anchor.as_str(),
        "transparent": edit.pad_fill_transparent,
    }))
}

fn cmd_edit_reset_section(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        section: String,
    }
    let p: P = parse_params("viewer.edit.resetSection", params)?;
    let edit = s.slot_mut::<QuickEditState>()?;
    match p.section.trim().to_ascii_lowercase().as_str() {
        "transform" => {
            edit.quarter_turns = 0;
            edit.flip_h = false;
            edit.flip_v = false;
        }
        "crop" => {
            edit.crop = None;
        }
        "resize" => {
            edit.resize_width = None;
            edit.resize_height = None;
            edit.fit_mode = EditFitMode::Scale;
            edit.anchor = EditAnchor9::Center;
            edit.pad_uniform = true;
            edit.pad_top = 0;
            edit.pad_right = 0;
            edit.pad_bottom = 0;
            edit.pad_left = 0;
            edit.pad_fill_transparent = true;
            edit.pad_fill_color = [255, 255, 255, 255];
            edit.filter = EditResampleFilter::Lanczos3;
        }
        other => {
            return Err(EngineError::InvalidParams {
                command: "viewer.edit.resetSection".to_string(),
                message: format!("unknown section `{other}`"),
            });
        }
    }
    Ok(json!({ "section": p.section }))
}

fn cmd_edit_reset_all(s: &mut Session, _: &Value) -> Result<Value> {
    *s.slot_mut::<QuickEditState>()? = QuickEditState::default();
    Ok(json!({ "reset": true }))
}

fn cmd_edit_save(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        path: Option<String>,
        #[serde(default = "default_quality")]
        quality: u8,
    }
    let p: P = parse_params("viewer.edit.save", params)?;
    let (src_path, w, h, rgba, view_rot_deg) = {
        let v = s.slot::<ViewerState>()?;
        let img = v.image.as_ref().ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?;
        let (w, h, rgba) = if let Some(lvl0) = img.pyramid.as_ref().and_then(|pyr| pyr.first()) {
            (lvl0.width, lvl0.height, lvl0.rgba8.as_ref().clone())
        } else {
            (img.overview_width, img.overview_height, img.rgba8.as_ref().clone())
        };
        (img.path.clone(), w, h, rgba, v.rotation_deg)
    };
    let mut pipe = s.slot::<QuickEditState>()?.to_pipeline();
    let view_q = ((view_rot_deg.rem_euclid(360.0) / 90.0).round() as u8) % 4;
    pipe.quarter_turns = (pipe.quarter_turns + view_q) % 4;

    let out_path = p.path.filter(|raw| !raw.trim().is_empty()).map_or(src_path, PathBuf::from);
    let fmt = format_from_path(&out_path);
    let quality = p.quality.clamp(1, 100);
    let (out_w, out_h, bytes) = apply_quick_edit_and_encode(w, h, rgba, &pipe, fmt, quality)?;
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| EngineError::Failed(format!("failed to create directory `{}`: {e}", parent.display())))?;
    }
    fs::write(&out_path, &bytes)
        .map_err(|e| EngineError::Failed(format!("failed to write `{}`: {e}", out_path.display())))?;

    if fmt != "pdf" {
        if let Ok(v) = s.slot_mut::<ViewerState>() {
            v.playlist_epoch = v.playlist_epoch.saturating_add(1);
        }
        let _ = crate::handlers::cmd_open_file(s, &json!({ "path": out_path.to_string_lossy() }));
    }

    let msg = {
        let ui = s.slot::<UiState>()?;
        let name = out_path.file_name().and_then(|n| n.to_str()).unwrap_or("image");
        ui.tr("viewer.edit.saved").replace("{file}", name)
    };
    let _ = s.execute(CommandInvocation::new("ui.notice.push", json!({ "message": msg })));
    Ok(json!({ "path": out_path, "width": out_w, "height": out_h, "bytes": bytes.len(), "format": fmt }))
}

const fn default_one() -> i32 {
    1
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

    fn test_session() -> Session {
        let mut install = Install::new();
        photon_image_viewer_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut session = Session::from_install(install);
        if let Ok(v) = session.slot_mut::<ViewerState>() {
            let generation = v.next_gen();
            v.image = Some(LoadedImage {
                path: PathBuf::from("test.png"),
                name: "test.png".to_string(),
                mime_type: "image/png".to_string(),
                width: 200,
                height: 100,
                overview_width: 200,
                overview_height: 100,
                rgba8: Arc::new(vec![128; 200 * 100 * 4]),
                pyramid: None,
                generation,
            });
        }
        session
    }

    #[test]
    fn quick_edit_is_non_destructive_and_undoable() -> Result<()> {
        let mut s = test_session();
        assert!(!s.can_undo());
        assert!(!s.slot::<QuickEditState>()?.is_dirty(200, 100));

        // 1. Rotate +90 -> 100x200
        s.execute(CommandInvocation::new("viewer.edit.rotate", json!({ "delta_quarters": 1 })))?;
        assert_eq!(s.slot::<QuickEditState>()?.output_dimensions(200, 100), (100, 200));
        assert!(s.can_undo());

        // 2. Flip H
        s.execute(CommandInvocation::new("viewer.edit.flip", json!({ "axis": "h" })))?;
        assert!(s.slot::<QuickEditState>()?.flip_h);

        // 3. Crop + Resize FitPad
        s.execute(CommandInvocation::new(
            "viewer.edit.setCrop",
            json!({ "x": 10, "y": 20, "width": 80, "height": 100 }),
        ))?;
        s.execute(CommandInvocation::new(
            "viewer.edit.setResize",
            json!({ "width": 128, "height": 128, "fit_mode": "fit_pad" }),
        ))?;
        assert_eq!(s.slot::<QuickEditState>()?.output_dimensions(200, 100), (128, 128));

        // 4. Undo Resize -> back to cropped 80x100
        s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
        assert_eq!(s.slot::<QuickEditState>()?.output_dimensions(200, 100), (80, 100));
        assert!(s.can_redo());

        // 5. Redo Resize -> back to 128x128
        s.execute(CommandInvocation::new("engine.history.redo", json!({})))?;
        assert_eq!(s.slot::<QuickEditState>()?.output_dimensions(200, 100), (128, 128));

        // 6. Reset all is also undoable
        s.execute(CommandInvocation::new("viewer.edit.resetAll", json!({})))?;
        assert!(!s.slot::<QuickEditState>()?.is_dirty(200, 100));
        s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
        assert_eq!(s.slot::<QuickEditState>()?.output_dimensions(200, 100), (128, 128));

        // Source LoadedImage was never mutated!
        let img = s.slot::<ViewerState>()?.image.as_ref().ok_or_else(|| EngineError::Failed("missing".into()))?;
        assert_eq!((img.width, img.height), (200, 100));
        Ok(())
    }

    #[test]
    fn save_after_crop_and_resize_reloads_new_image_and_resets_edit_state() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("photon-image-viewer-quick-edit-reload-{}", std::process::id()));
        fs::create_dir_all(&dir).map_err(|e| EngineError::Failed(e.to_string()))?;
        let crop_out = dir.join("cropped.png");
        let resize_out = dir.join("resized.png");

        let mut s = test_session();
        let initial_gen = s.slot::<ViewerState>()?.image.as_ref().map_or(0, |i| i.generation);

        // Crop to 80x60 and save -> reloads 80x60 image and clears QuickEditState
        s.execute(CommandInvocation::new(
            "viewer.edit.setCrop",
            json!({ "x": 10, "y": 20, "width": 80, "height": 60 }),
        ))?;
        s.execute(CommandInvocation::new("viewer.edit.save", json!({ "path": crop_out.to_string_lossy() })))?;
        {
            let v = s.slot::<ViewerState>()?;
            let img = v.image.as_ref().ok_or_else(|| EngineError::Failed("missing reloaded image".into()))?;
            assert_eq!((img.width, img.height), (80, 60));
            assert_ne!(img.generation, initial_gen);
            assert_eq!(img.path.file_name(), crop_out.file_name());
        }
        assert_eq!(*s.slot::<QuickEditState>()?, QuickEditState::default());

        // Resize to 40x30 and save -> reloads 40x30 image and clears QuickEditState
        let cropped_gen = s.slot::<ViewerState>()?.image.as_ref().map_or(0, |i| i.generation);
        s.execute(CommandInvocation::new("viewer.edit.setResize", json!({ "width": 40, "height": 30 })))?;
        s.execute(CommandInvocation::new("viewer.edit.save", json!({ "path": resize_out.to_string_lossy() })))?;
        {
            let v = s.slot::<ViewerState>()?;
            let img = v.image.as_ref().ok_or_else(|| EngineError::Failed("missing resized image".into()))?;
            assert_eq!((img.width, img.height), (40, 30));
            assert_ne!(img.generation, cropped_gen);
            assert_eq!(img.path.file_name(), resize_out.file_name());
        }
        assert_eq!(*s.slot::<QuickEditState>()?, QuickEditState::default());

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
