//! Unified engine facade (`L3`) assembling modular command tables and slots for Photon Image Viewer.
//!
//! Frontends (RPC, automation, and the `iced` + `wgpu` GUI shell) construct [`Session::viewer`]
//! and interact solely through [`CommandInvocation`]s and snapshots.

use std::collections::BTreeMap;

pub use photon_image_viewer_codecs::downsample_2x_region;
pub use photon_image_viewer_codecs::{decode_png_rgba8, save_rgba8_png};
pub use photon_image_viewer_engine_core::registry::{
    CommandInfo, CommandRegistry, CommandSpec, Install, SlotInit, Table,
};
pub use photon_image_viewer_engine_core::{
    CommandInvocation, CommandOutput, CommandSource, DebugLogEntry, EngineError, EngineEvent, HistoryEntryInfo,
    JournalEntry, Result, Session as CoreSession,
};
pub use photon_image_viewer_engine_ui::{
    AppSettings, ButtonVariant, ControlSpec, ControlStatus, DIALOG_TAB_FIELD_KEY, DebugScreenshotReport,
    DebugScreenshotRequest, DesignTokens, DialogButton, DialogButtonSlot, DialogFieldKind, DialogFieldSpec,
    DialogState, DialogTabPlacement, DialogTabSpec, I18nCatalog, IconId, Locale, LogicalWindow, Notice, OcrEnginePref,
    PreviewFilter, Rgba8, SettingsSlot, StartupWindowFit, UiAppearance, UiFontFamily, UiFontSize, UiIconSize,
    UiScalePreference, UiState, UiThemeMode, attach_storage,
};
pub use photon_image_viewer_engine_viewer::{
    Anchor9, BUILD_VERSION, BgEngineKind, BgEngineMode, BgOutputKind, BgOutputMode, BgPreviewKind, BgPreviewMode,
    BgRemoveParams, BgRemoveState, ColorAdjustParams, ColorAdjustPreset, ColorAdjustState, CropSpec, DecodeBudget,
    DenoiseMethod, DenoiseMethodKind, DenoiseParams, DenoiseState, EDGE_NAV_ZONE_WIDTH, EditAnchor9, EditCropRect,
    EditFitMode, EditResampleFilter, ExtraToolKind, GeminiCorner, GeminiCornerKind, GeminiDetectionReport,
    GeminiModeKind, GeminiRemoveMode, GeminiSizeKind, GeminiSizePreset, GeminiWatermarkParams, GeminiWatermarkState,
    LAMA_APPROX_SIZE_MB, LAMA_MODEL_FILE, LoadStatus, LoadedImage, ManhwaFitMode, MipLevel, OnnxModelSpec, PadFill,
    PadMargins, PaddedTileRgba, PageSpread, PlaylistEntry, QuickEditPipeline, QuickEditState, QuickEditTab, RembgModel,
    RembgModelKind, ResampleFilter, ResizeFitMode, SUPPORTED_IMAGE_MIME_TYPES, TILE_CONTENT_PX, TILE_GUARD_PX,
    TILE_SIZE_PX, ViewMode, ViewerState, WatermarkMethod, WatermarkMethodKind, WatermarkRegion, WatermarkRegionSpec,
    WatermarkRemoveParams, WatermarkShape, WatermarkShapeKind, WatermarkState, adjust_color_and_encode_rgba,
    adjust_color_rgba, apply_quick_edit_and_encode, apply_quick_edit_rgba, choose_lod, clamp_crop_rect,
    compute_edge_nav_overlap, compute_fit_pad_rect, compute_gemini_roi, compute_output_dimensions, compute_spreads,
    compute_startup_window_size, delete_lama_model, delete_onnx_model, denoise_and_encode_rgba, denoise_rgba,
    detect_gemini_watermark_report, detect_mime_type, download_lama_model, download_onnx_model,
    enable_async_decode_with as enable_async_decode, estimate_noise_level, extract_padded_tile_rgba8,
    is_lama_model_downloaded, is_onnx_model_downloaded, lama_model_path, mime_from_extension, model_spec,
    onnx_model_path, onnx_models_dir, onnx_models_display_dir, remove_background_and_encode, remove_background_rgba,
    remove_gemini_watermark_and_encode, remove_gemini_watermark_for_preview, remove_gemini_watermark_rgba,
    remove_gemini_watermark_with_report, remove_watermarks_and_encode, remove_watermarks_rgba, resolve_startup_path,
    rotated_dimensions, step_spread_index,
};

use photon_image_viewer_engine_core::registry::{always_enabled, parse_params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Domain-agnostic key/value configuration slot demonstrating undoable module state.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    pub values: BTreeMap<String, Value>,
}

/// Assembles all modules required by the `photon-image-viewer` profile into an [`Install`].
pub fn viewer_install() -> Install {
    let mut install = Install::new();
    photon_image_viewer_engine_ui::register(&mut install);
    photon_image_viewer_engine_viewer::register(&mut install);
    install.add_undoable_slot::<AppConfig>();
    install.add_table(config_table());
    install
}

/// Assembles all built-in modules (`engine-ui`, `engine-viewer`, `app-config`) into an [`Install`].
pub fn default_install() -> Install {
    viewer_install()
}

fn config_table() -> Table {
    ("app-config", || {
        vec![
            CommandSpec {
                id: "config.set",
                label: "Set Config",
                summary: "Set a key/value entry in undoable AppConfig state",
                params_schema: json!({
                    "type": "object",
                    "required": ["key", "value"],
                    "properties": {
                        "key": { "type": "string" },
                        "value": {}
                    }
                }),
                enabled: always_enabled,
                run: |s, params| {
                    #[derive(Deserialize)]
                    struct P {
                        key: String,
                        value: Value,
                    }
                    let p: P = parse_params("config.set", params)?;
                    if p.key.trim().is_empty() {
                        return Err(EngineError::InvalidParams {
                            command: "config.set".to_string(),
                            message: "key must not be empty".to_string(),
                        });
                    }
                    let cfg = s.slot_mut::<AppConfig>()?;
                    cfg.values.insert(p.key.clone(), p.value.clone());
                    Ok(json!({ "key": p.key, "value": p.value }))
                },
                journal: true,
                undoable: true,
            },
            CommandSpec {
                id: "config.get",
                label: "Get Config",
                summary: "Read all entries from AppConfig state",
                params_schema: json!({ "type": "object" }),
                enabled: always_enabled,
                run: |s, _| {
                    let cfg = s.slot::<AppConfig>()?;
                    Ok(serde_json::to_value(cfg).unwrap_or(Value::Null))
                },
                journal: false,
                undoable: false,
            },
        ]
    })
}

/// Engine session with all default modules installed.
pub struct Session(CoreSession);

impl Session {
    /// Builds an in-memory session configured for `Photon Image Viewer` (no disk side effects).
    pub fn viewer() -> Self {
        Self(CoreSession::from_install(viewer_install()))
    }

    /// Builds a desktop viewer session loaded from and persisted to [`AppSettings::default_path`].
    pub fn viewer_desktop() -> Self {
        let mut session = Self::viewer();
        let _ = attach_storage(&mut session, AppSettings::default_path());
        session
    }

    pub fn new() -> Self {
        Self::viewer()
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl std::ops::Deref for Session {
    type Target = CoreSession;

    fn deref(&self) -> &CoreSession {
        &self.0
    }
}

impl std::ops::DerefMut for Session {
    fn deref_mut(&mut self) -> &mut CoreSession {
        &mut self.0
    }
}

#[cfg(test)]
mod tests {
    use super::{CommandRegistry, viewer_install};

    #[test]
    fn viewer_profile_has_no_duplicate_command_ids() {
        let install = viewer_install();
        assert!(CommandRegistry::find_duplicate_ids(&install).is_empty());
    }
}
