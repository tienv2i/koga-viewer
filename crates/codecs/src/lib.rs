//! Shared image decoding, streaming overview, EXIF, MIME sniffing, thumbnail worker, and encoding (`L1`, zero GUI).
//!
//! Used by both `L2` domain engines (`engine-viewer`, future `engine-editor`) and `L5` GUI tile/thumbnail caches.

pub mod bg_onnx;
pub mod bg_remove;
pub mod color_adjust;
pub mod decode;
pub mod denoise;
pub mod edit;
pub mod encode;
pub mod exif;
pub mod gemini_dewatermark;
pub mod icns;
pub mod jp2;
pub mod mime;
pub mod ocr_onnx;
pub mod ocr_translate;
pub mod page_cache;
pub mod probe;
pub mod stream;
pub mod thumbnail;
pub mod watermark_onnx;
pub mod watermark_remove;

pub use bg_onnx::{
    OnnxModelSpec, delete_onnx_model, download_onnx_model, is_onnx_model_downloaded, model_spec, onnx_model_path,
    onnx_models_dir, onnx_models_display_dir,
};
pub use bg_remove::{
    BgEngineMode, BgOutputMode, BgPreviewMode, BgRemoveParams, RembgModel, remove_background_and_encode,
    remove_background_rgba,
};
pub use color_adjust::{ColorAdjustParams, adjust_color_and_encode_rgba, adjust_color_rgba};
pub use decode::{
    DecodeBudget, DecodedImageData, EDGE_NAV_ZONE_WIDTH, MipLevel, PaddedTileRgba, TILE_CONTENT_PX, TILE_GUARD_PX,
    TILE_SIZE_PX, build_mip_pyramid, choose_lod, compute_edge_nav_overlap, decode_dynamic_image_from_path,
    decode_file_with_budget, decode_png_rgba8, downsample_2x_region, downsample_2x_rgba8, extract_padded_tile_rgba8,
    probe_image_dimensions,
};
pub use denoise::{DenoiseMethod, DenoiseParams, denoise_and_encode_rgba, denoise_rgba, estimate_noise_level};
pub use edit::{
    Anchor9, EditCropRect, PadFill, PadMargins, QuickEditPipeline, ResampleFilter, ResizeFitMode,
    apply_quick_edit_and_encode, apply_quick_edit_rgba, clamp_crop_rect, compute_fit_pad_rect,
    compute_output_dimensions, rotated_dimensions,
};
pub use encode::{
    EXPORT_FORMATS, encode_png_grayscale8, encode_png_rgba16, encode_rgba_image, rotate_and_encode_rgba,
    rotate_rgba_quadrant, save_rgba8_png,
};
pub use gemini_dewatermark::{
    GeminiCorner, GeminiDetectionReport, GeminiRemoveMode, GeminiSizePreset, GeminiWatermarkParams, compute_gemini_roi,
    detect_gemini_watermark_report, remove_gemini_watermark_and_encode, remove_gemini_watermark_for_preview,
    remove_gemini_watermark_rgba, remove_gemini_watermark_with_report,
};
pub use icns::decode_icns_from_bytes;
pub use jp2::{decode_jp2_from_bytes, decode_jp2_overview_from_path, probe_jp2_dimensions};
pub use mime::{SUPPORTED_IMAGE_MIME_TYPES, detect_mime_type, mime_from_extension};
pub use ocr_onnx::{
    LazyOcrRuntime, OcrEngine, OcrModelAsset, delete_ocr_models, download_ocr_models, is_ocr_model_downloaded,
    ocr_asset_path, ocr_model_assets,
};
pub use ocr_translate::{
    OcrTranslateRequest, TranslationBlock, delete_translation_sidecar, google_translate_ureq, load_and_crop_for_ocr,
    load_translation_sidecar, run_ocr_and_translate, save_translation_sidecar, translation_sidecar_path,
};
pub use page_cache::{DecodedPageEvent, PageDecodeCoordinator, ProbedDimEvent};
pub use probe::{decode_page_rgba8, parse_isobmff_dimensions, probe_fast_dimensions};
pub use stream::{OverviewAccumulator, stream_file_overview};
pub use thumbnail::{LoadedThumbnail, ThumbEvent, ThumbnailCoordinator, decode_thumbnail_rgba8};
pub use watermark_onnx::{
    LAMA_APPROX_SIZE_MB, LAMA_MODEL_FILE, delete_lama_model, download_lama_model, is_lama_model_downloaded,
    lama_model_path,
};
pub use watermark_remove::{
    WatermarkMethod, WatermarkRegion, WatermarkRemoveParams, WatermarkShape, remove_watermarks_and_encode,
    remove_watermarks_rgba,
};
