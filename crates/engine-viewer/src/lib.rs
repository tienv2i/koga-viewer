//! Headless image viewer state, commands, export/print, and trash handlers (`L2`, zero GUI).

mod about;
pub use about::BUILD_VERSION;
pub mod bg_remove;
pub mod color_adjust;
mod controls;
pub mod denoise;
mod export;
pub mod external;
pub mod extra_tools;
pub mod gemini;
mod handlers;
pub mod i18n;
pub mod quick_edit;
mod state;
mod trash;
pub mod view_mode;
pub mod watermark;

use photon_image_viewer_engine_core::registry::Install;

pub use bg_remove::{BgEngineKind, BgOutputKind, BgPreviewKind, BgRemoveState, RembgModelKind, bg_remove_table};
pub use color_adjust::{ColorAdjustPreset, ColorAdjustState, color_adjust_table};
pub use controls::install_viewer_controls;
pub use denoise::{DenoiseMethodKind, DenoiseState, denoise_table};
pub use export::{compute_startup_window_size, resolve_startup_path};
pub use gemini::{GeminiCornerKind, GeminiModeKind, GeminiSizeKind, GeminiWatermarkState, gemini_table};
pub use handlers::{enable_async_decode, enable_async_decode_with, viewer_table};
pub use photon_image_viewer_codecs::{
    Anchor9, BgEngineMode, BgOutputMode, BgPreviewMode, BgRemoveParams, ColorAdjustParams, DecodeBudget,
    DecodedImageData, DenoiseMethod, DenoiseParams, EDGE_NAV_ZONE_WIDTH, EditCropRect, GeminiCorner,
    GeminiDetectionReport, GeminiRemoveMode, GeminiSizePreset, GeminiWatermarkParams, LAMA_APPROX_SIZE_MB,
    LAMA_MODEL_FILE, MipLevel, OnnxModelSpec, PadFill, PadMargins, PaddedTileRgba, QuickEditPipeline, RembgModel,
    ResampleFilter, ResizeFitMode, SUPPORTED_IMAGE_MIME_TYPES, TILE_CONTENT_PX, TILE_GUARD_PX, TILE_SIZE_PX,
    WatermarkMethod, WatermarkRegion, WatermarkRemoveParams, WatermarkShape, adjust_color_and_encode_rgba,
    adjust_color_rgba, apply_quick_edit_and_encode, apply_quick_edit_rgba, build_mip_pyramid, choose_lod,
    clamp_crop_rect, compute_edge_nav_overlap, compute_fit_pad_rect, compute_gemini_roi, compute_output_dimensions,
    decode_file_with_budget, delete_lama_model, delete_onnx_model, denoise_and_encode_rgba, denoise_rgba,
    detect_gemini_watermark_report, detect_mime_type, download_lama_model, download_onnx_model, estimate_noise_level,
    extract_padded_tile_rgba8, is_lama_model_downloaded, is_onnx_model_downloaded, lama_model_path,
    mime_from_extension, model_spec, onnx_model_path, onnx_models_dir, onnx_models_display_dir,
    remove_background_and_encode, remove_background_rgba, remove_gemini_watermark_and_encode,
    remove_gemini_watermark_for_preview, remove_gemini_watermark_rgba, remove_gemini_watermark_with_report,
    remove_watermarks_and_encode, remove_watermarks_rgba, rotated_dimensions,
};
pub use quick_edit::{
    CropSpec, EditAnchor9, EditFitMode, EditResampleFilter, QuickEditState, QuickEditTab, quick_edit_table,
};
pub use state::{AsyncDecodeHook, ExtraToolKind, LoadStatus, LoadedImage, PlaylistEntry, ViewerState};
pub use view_mode::{ManhwaFitMode, PageSpread, ViewMode, compute_spreads, step_spread_index, view_mode_table};
pub use watermark::{WatermarkMethodKind, WatermarkRegionSpec, WatermarkShapeKind, WatermarkState, watermark_table};

/// Registers the `ViewerState` slot, undoable tool slots, viewer commands, controls, and i18n entries.
pub fn register(install: &mut Install) {
    install.add_slot::<ViewerState>();
    install.add_slot::<AsyncDecodeHook>();
    install.add_undoable_slot::<QuickEditState>();
    install.add_undoable_slot::<DenoiseState>();
    install.add_undoable_slot::<ColorAdjustState>();
    install.add_undoable_slot::<GeminiWatermarkState>();
    install.add_undoable_slot::<BgRemoveState>();
    install.add_undoable_slot::<WatermarkState>();
    install.add_table(viewer_table());
    install.add_table(view_mode_table());
    install.add_table(quick_edit_table());
    install.add_table(denoise_table());
    install.add_table(color_adjust_table());
    install.add_table(gemini_table());
    install.add_table(bg_remove_table());
    install.add_table(watermark_table());
    install.add_init(install_viewer_controls);
}
