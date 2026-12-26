//! Local controller (`L6`) for the Color Adjustments Extra Tool: manages smooth slider drafts
//! and real-time GPU shader preview uniforms (zero CPU buffer cloning, full LOD tiles preserved).

use std::path::Path;

use photon_image_viewer_engine::{
    ColorAdjustParams, ColorAdjustPreset, ColorAdjustState, CommandInvocation, ExtraToolKind,
};
use serde_json::json;

use crate::snapshot::{ColorAdjustField, ColorAdjustMsg, UiSnapshot};

pub enum ColorAdjustAction {
    None,
    Dispatch(String, CommandInvocation),
    OpenSaveCopyDialog { suggested_path: String, format: String },
}

pub struct ColorAdjustController {
    pub compare_original: bool,
    pub pending_save_copy: bool,
    pub draft: ColorAdjustParams,
    last_image_gen: u64,
    last_synced: ColorAdjustState,
}

impl Default for ColorAdjustController {
    fn default() -> Self {
        let d = ColorAdjustState::default();
        Self {
            compare_original: false,
            pending_save_copy: false,
            draft: d.to_params(),
            last_image_gen: 0,
            last_synced: d,
        }
    }
}

impl ColorAdjustController {
    pub fn sync_into_snapshot(&mut self, snap: &mut UiSnapshot) {
        let image_gen = snap.viewer.image.as_ref().map_or(0, |img| img.generation);
        if image_gen != self.last_image_gen {
            self.last_image_gen = image_gen;
            self.compare_original = false;
        }
        if snap.color_adjust != self.last_synced {
            self.draft = snap.color_adjust.to_params();
            self.last_synced = snap.color_adjust;
        }
        let active = snap.viewer.extra_tools_open && snap.viewer.extra_tool == ExtraToolKind::ColorAdjustments;
        if active {
            snap.compare_original = self.compare_original;
        }
        let shader_active = active
            && !self.compare_original
            && snap.color_adjust.enabled
            && !snap.color_adjust.preview_baked
            && self.draft != ColorAdjustParams::default();
        snap.color_adjust_draft = self.draft;
        snap.color_adjust_shader_params = shader_active.then(|| self.draft.to_shader_array());
    }

    pub fn handle_message(&mut self, msg: ColorAdjustMsg, snap: &UiSnapshot) -> ColorAdjustAction {
        match msg {
            ColorAdjustMsg::Undo => ColorAdjustAction::Dispatch(
                "color_adjust.undo".into(),
                CommandInvocation::new("engine.history.undo", json!({})),
            ),
            ColorAdjustMsg::Redo => ColorAdjustAction::Dispatch(
                "color_adjust.redo".into(),
                CommandInvocation::new("engine.history.redo", json!({})),
            ),
            ColorAdjustMsg::ToggleCompare => {
                self.compare_original = !self.compare_original;
                ColorAdjustAction::None
            }
            ColorAdjustMsg::SetEnabled(enabled) => ColorAdjustAction::Dispatch(
                "color_adjust.enabled".into(),
                CommandInvocation::new("viewer.colorAdjust.setParams", json!({ "enabled": enabled })),
            ),
            ColorAdjustMsg::Reset => ColorAdjustAction::Dispatch(
                "color_adjust.reset".into(),
                CommandInvocation::new("viewer.colorAdjust.reset", json!({})),
            ),
            ColorAdjustMsg::ApplyPreset(preset) => self.dispatch_preset(preset),
            ColorAdjustMsg::FieldChanged(field, v) => {
                let (min, max) = field.bounds();
                *self.draft_mut(field) = v.clamp(min, max);
                ColorAdjustAction::None
            }
            ColorAdjustMsg::FieldRelease(field) => {
                let val = self.draft_val(field);
                self.dispatch_param(field.param_key(), val)
            }
            ColorAdjustMsg::SaveCopy => suggested_save(snap),
            ColorAdjustMsg::SaveOverwrite => {
                if snap.viewer.image.is_none() {
                    ColorAdjustAction::None
                } else {
                    ColorAdjustAction::Dispatch(
                        "color_adjust.save".into(),
                        CommandInvocation::new("viewer.colorAdjust.saveOverwrite", json!({})),
                    )
                }
            }
        }
    }

    fn draft_mut(&mut self, field: ColorAdjustField) -> &mut i16 {
        match field {
            ColorAdjustField::Exposure => &mut self.draft.exposure,
            ColorAdjustField::Brightness => &mut self.draft.brightness,
            ColorAdjustField::Contrast => &mut self.draft.contrast,
            ColorAdjustField::Gamma => &mut self.draft.gamma,
            ColorAdjustField::Highlights => &mut self.draft.highlights,
            ColorAdjustField::Shadows => &mut self.draft.shadows,
            ColorAdjustField::Hue => &mut self.draft.hue,
            ColorAdjustField::Saturation => &mut self.draft.saturation,
            ColorAdjustField::Value => &mut self.draft.value,
            ColorAdjustField::Vibrance => &mut self.draft.vibrance,
            ColorAdjustField::Temperature => &mut self.draft.temperature,
            ColorAdjustField::Tint => &mut self.draft.tint,
        }
    }

    const fn draft_val(&self, field: ColorAdjustField) -> i16 {
        match field {
            ColorAdjustField::Exposure => self.draft.exposure,
            ColorAdjustField::Brightness => self.draft.brightness,
            ColorAdjustField::Contrast => self.draft.contrast,
            ColorAdjustField::Gamma => self.draft.gamma,
            ColorAdjustField::Highlights => self.draft.highlights,
            ColorAdjustField::Shadows => self.draft.shadows,
            ColorAdjustField::Hue => self.draft.hue,
            ColorAdjustField::Saturation => self.draft.saturation,
            ColorAdjustField::Value => self.draft.value,
            ColorAdjustField::Vibrance => self.draft.vibrance,
            ColorAdjustField::Temperature => self.draft.temperature,
            ColorAdjustField::Tint => self.draft.tint,
        }
    }

    fn dispatch_preset(&self, preset: ColorAdjustPreset) -> ColorAdjustAction {
        ColorAdjustAction::Dispatch(
            "color_adjust.preset".into(),
            CommandInvocation::new("viewer.colorAdjust.applyPreset", json!({ "preset": preset.as_str() })),
        )
    }

    fn dispatch_param(&self, key: &str, value: i16) -> ColorAdjustAction {
        ColorAdjustAction::Dispatch(
            format!("color_adjust.{key}"),
            CommandInvocation::new("viewer.colorAdjust.setParams", json!({ key: value })),
        )
    }
}

fn suggested_save(snap: &UiSnapshot) -> ColorAdjustAction {
    let Some(img) = &snap.viewer.image else {
        return ColorAdjustAction::None;
    };
    let path = Path::new(&img.path);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
    let format = match ext.as_str() {
        "jpg" | "jpeg" => "jpeg",
        "webp" => "webp",
        "bmp" => "bmp",
        "tif" | "tiff" => "tiff",
        _ => "png",
    };
    let save_ext = if format == "jpeg" { "jpg" } else { format };
    let suggested = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(format!("{stem}_color.{save_ext}")),
        _ => Path::new(&format!("{stem}_color.{save_ext}")).to_path_buf(),
    };
    ColorAdjustAction::OpenSaveCopyDialog {
        suggested_path: suggested.to_string_lossy().into_owned(),
        format: format.into(),
    }
}
