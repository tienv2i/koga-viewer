//! Read-only UI + Viewer snapshot extracted from Engine Core and message types emitted by views.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use iced::futures::channel::mpsc;
use iced::widget::image::Handle;
use iced::{Point, Size, mouse, window};
use photon_image_viewer_codecs::{OcrEngine, TranslationBlock};
use photon_image_viewer_engine::{
    AppConfig, BgEngineKind, BgOutputKind, BgPreviewKind, BgRemoveState, ColorAdjustParams, ColorAdjustPreset,
    ColorAdjustState, ControlStatus, DebugLogEntry, DenoiseMethodKind, DenoiseState, EditAnchor9, EditFitMode,
    EditResampleFilter, ExtraToolKind, GeminiCornerKind, GeminiDetectionReport, GeminiModeKind, GeminiSizeKind,
    GeminiWatermarkState, ManhwaFitMode, QuickEditState, QuickEditTab, RembgModelKind, Session, UiState, ViewMode,
    ViewerState, WatermarkMethodKind, WatermarkRegionSpec, WatermarkShapeKind, WatermarkState,
};
use photon_image_viewer_system_dialog::SystemDialogResult;
use photon_image_viewer_ui_iced_kit::quick_edit_kit::{ColorPickerEvent, SizeFormEvent};
use photon_image_viewer_ui_iced_kit::{ControlLookup, KitEvent};
use photon_image_viewer_ui_kit::{CropDragHandle, ShortcutAction, SizeFormState};
use serde_json::Value;

use crate::reading_controller::ReadingViewData;
use crate::translate_controller::TranslateViewData;

pub type TileKey = (u64, u8, u32, u32);
pub type TileEntry = (u32, u32, Handle);
pub type TileHandleMap = BTreeMap<TileKey, TileEntry>;
pub type ThumbHandleMap = BTreeMap<PathBuf, (u64, Handle)>;

/// Immutable view-model snapshot rendered by every synchronized GUI window.
#[derive(Clone)]
pub struct UiSnapshot {
    pub revision: u64,
    pub ui: UiState,
    pub viewer: ViewerState,
    pub quick_edit: QuickEditState,
    pub can_undo: bool,
    pub can_redo: bool,
    pub edit_tab: QuickEditTab,
    pub compare_original: bool,
    pub crop_form: SizeFormState,
    pub resize_form: SizeFormState,
    pub pad_texts: [String; 4],
    pub pad_hex_text: String,
    pub pad_draft_color: [u8; 4],
    pub crop_hover_handle: Option<CropDragHandle>,
    pub edit_preview_handle: Option<(u32, u32, Handle)>,
    pub denoise: DenoiseState,
    pub denoise_preview_handle: Option<Handle>,
    pub denoise_draft_luma: u8,
    pub denoise_draft_chroma: u8,
    pub denoise_draft_detail: u8,
    pub denoise_draft_strength: u8,
    pub color_adjust: ColorAdjustState,
    pub color_adjust_shader_params: Option<[f32; 12]>,
    pub color_adjust_draft: ColorAdjustParams,
    pub gemini: GeminiWatermarkState,
    pub gemini_preview_handle: Option<Handle>,
    pub gemini_shader_params: Option<photon_image_viewer_ui_iced_kit::GeminiShaderParams>,
    pub gemini_report: Option<GeminiDetectionReport>,
    pub gemini_draft_logo_value: u8,
    pub gemini_draft_alpha_scale: u16,
    pub gemini_draft_offset_x: i32,
    pub gemini_draft_offset_y: i32,
    pub gemini_draft_strength: u8,
    pub gemini_draft_size: u32,
    pub gemini_draft_mx: u32,
    pub gemini_draft_my: u32,
    pub gemini_draft_rect: Option<photon_image_viewer_engine::EditCropRect>,
    pub bg_remove: BgRemoveState,
    pub bg_preview_handle: Option<Handle>,
    pub bg_model_downloaded: bool,
    pub bg_model_downloading: bool,
    pub bg_models_dir: String,
    pub bg_error: Option<String>,
    pub bg_draft_tolerance: u8,
    pub bg_draft_feather: u8,
    pub bg_draft_edge_shift: i8,
    pub bg_draft_blur: u8,
    pub bg_draft_key_color: [u8; 4],
    pub bg_key_hex: String,
    pub bg_draft_replace_color: [u8; 4],
    pub bg_replace_hex: String,
    pub watermark: WatermarkState,
    pub wm_preview_handle: Option<Handle>,
    pub wm_lama_downloaded: bool,
    pub wm_lama_downloading: bool,
    pub wm_error: Option<String>,
    pub wm_draft_regions: Vec<WatermarkRegionSpec>,
    pub wm_draft_strength: u8,
    pub wm_draft_feather: u8,
    pub wm_draft_sensitivity: u8,
    pub collapsed_cards: BTreeSet<String>,
    pub reading: ReadingViewData,
    pub translate: TranslateViewData,
    pub ai_auto_unload_secs: u32,
    pub view_mode_popover_open: bool,
    pub translate_overlay_open: bool,
    pub sidebar_collapsed: bool,
    pub image_handle: Option<Handle>,
    pub tile_handles: TileHandleMap,
    pub thumb_handles: ThumbHandleMap,
    pub canvas_pointer: Option<Point>,
    pub dialog_pos: Option<[f32; 2]>,
    pub dialog_size: Option<[f32; 2]>,
    pub context_menu: Option<Point>,
    pub app_menu_open: bool,
    pub controls: Vec<ControlStatus>,
    pub config: AppConfig,
    pub debug_logs: Vec<DebugLogEntry>,
    pub dialog_field_values: BTreeMap<(u64, String), Value>,
    pub dialog_field_strings: BTreeMap<(u64, String), String>,
}

impl Default for UiSnapshot {
    fn default() -> Self {
        Self {
            revision: 1,
            ui: UiState::default(),
            viewer: ViewerState::default(),
            quick_edit: QuickEditState::default(),
            can_undo: false,
            can_redo: false,
            edit_tab: QuickEditTab::Transform,
            compare_original: false,
            crop_form: SizeFormState::new(1, 1, false),
            resize_form: SizeFormState::new(1, 1, true),
            pad_texts: ["0".to_string(), "0".to_string(), "0".to_string(), "0".to_string()],
            pad_hex_text: "#FFFFFF".to_string(),
            pad_draft_color: [255, 255, 255, 255],
            crop_hover_handle: None,
            edit_preview_handle: None,
            denoise: DenoiseState::default(),
            denoise_preview_handle: None,
            denoise_draft_luma: 30,
            denoise_draft_chroma: 55,
            denoise_draft_detail: 20,
            denoise_draft_strength: 100,
            color_adjust: ColorAdjustState::default(),
            color_adjust_shader_params: None,
            color_adjust_draft: ColorAdjustParams::default(),
            gemini: GeminiWatermarkState::default(),
            gemini_preview_handle: None,
            gemini_shader_params: None,
            gemini_report: None,
            gemini_draft_logo_value: 255,
            gemini_draft_alpha_scale: 100,
            gemini_draft_offset_x: 0,
            gemini_draft_offset_y: 0,
            gemini_draft_strength: 100,
            gemini_draft_size: 48,
            gemini_draft_mx: 32,
            gemini_draft_my: 32,
            gemini_draft_rect: None,
            bg_remove: BgRemoveState::default(),
            bg_preview_handle: None,
            bg_model_downloaded: false,
            bg_model_downloading: false,
            bg_models_dir: String::new(),
            bg_error: None,
            bg_draft_tolerance: 28,
            bg_draft_feather: 2,
            bg_draft_edge_shift: 0,
            bg_draft_blur: 10,
            bg_draft_key_color: [255, 255, 255, 255],
            bg_key_hex: "#FFFFFF".to_string(),
            bg_draft_replace_color: [255, 255, 255, 255],
            bg_replace_hex: "#FFFFFF".to_string(),
            watermark: WatermarkState::default(),
            wm_preview_handle: None,
            wm_lama_downloaded: false,
            wm_lama_downloading: false,
            wm_error: None,
            wm_draft_regions: Vec::new(),
            wm_draft_strength: 100,
            wm_draft_feather: 4,
            wm_draft_sensitivity: 55,
            collapsed_cards: BTreeSet::new(),
            reading: ReadingViewData::default(),
            translate: TranslateViewData::default(),
            ai_auto_unload_secs: 300,
            view_mode_popover_open: false,
            translate_overlay_open: false,
            sidebar_collapsed: false,
            image_handle: None,
            tile_handles: BTreeMap::new(),
            thumb_handles: BTreeMap::new(),
            canvas_pointer: None,
            dialog_pos: None,
            dialog_size: None,
            context_menu: None,
            app_menu_open: false,
            controls: Vec::new(),
            config: AppConfig::default(),
            debug_logs: Vec::new(),
            dialog_field_values: BTreeMap::new(),
            dialog_field_strings: BTreeMap::new(),
        }
    }
}

impl UiSnapshot {
    pub fn from_session(
        session: &Session,
        prev_handle: Option<(u64, Handle)>,
        tile_handles: TileHandleMap,
        prev_thumbs: &ThumbHandleMap,
        canvas_pointer: Option<Point>,
        dialog_pos: Option<[f32; 2]>,
        dialog_size: Option<[f32; 2]>,
    ) -> Self {
        let ui = session.slot::<UiState>().cloned().unwrap_or_default();
        let viewer = session.slot::<ViewerState>().cloned().unwrap_or_default();
        let quick_edit = session.slot::<QuickEditState>().cloned().unwrap_or_default();
        let denoise = session.slot::<DenoiseState>().cloned().unwrap_or_default();
        let color_adjust = session.slot::<ColorAdjustState>().copied().unwrap_or_default();
        let gemini = session.slot::<GeminiWatermarkState>().cloned().unwrap_or_default();
        let bg_remove = session.slot::<BgRemoveState>().cloned().unwrap_or_default();
        let watermark = session.slot::<WatermarkState>().cloned().unwrap_or_default();
        let can_undo = session.can_undo();
        let can_redo = session.can_redo();
        let controls = ui.control_statuses(session);
        let config = session.slot::<AppConfig>().cloned().unwrap_or_default();
        let ai_auto_unload_secs =
            session.slot::<photon_image_viewer_engine::AppSettings>().map_or(300, |s| s.ai_auto_unload_secs);
        let debug_logs = session.debug_logs().iter().cloned().collect();

        let image_handle = viewer.image.as_ref().map(|img| {
            if let Some((prev_gen, h)) = prev_handle
                && prev_gen == img.generation
            {
                return h;
            }
            Handle::from_rgba(img.overview_width, img.overview_height, img.rgba8.as_ref().clone())
        });

        let thumb_handles = prev_thumbs.clone();

        let mut dialog_field_values = BTreeMap::new();
        let mut dialog_field_strings = BTreeMap::new();
        for d in &ui.dialogs {
            for (k, v) in &d.fields {
                let s = match v {
                    Value::String(text) => text.clone(),
                    Value::Null => String::new(),
                    other => other.to_string(),
                };
                dialog_field_values.insert((d.id, k.clone()), v.clone());
                dialog_field_strings.insert((d.id, k.clone()), s);
            }
        }
        Self {
            revision: session.revision(),
            ui,
            viewer,
            quick_edit,
            can_undo,
            can_redo,
            edit_tab: QuickEditTab::Transform,
            compare_original: false,
            crop_form: SizeFormState::new(1, 1, false),
            resize_form: SizeFormState::new(1, 1, true),
            pad_texts: ["0".to_string(), "0".to_string(), "0".to_string(), "0".to_string()],
            pad_hex_text: "#FFFFFF".to_string(),
            pad_draft_color: [255, 255, 255, 255],
            crop_hover_handle: None,
            edit_preview_handle: None,
            denoise_draft_luma: denoise.luma,
            denoise_draft_chroma: denoise.chroma,
            denoise_draft_detail: denoise.detail,
            denoise_draft_strength: denoise.strength,
            denoise,
            denoise_preview_handle: None,
            color_adjust_draft: color_adjust.to_params(),
            color_adjust,
            color_adjust_shader_params: None,
            gemini_draft_logo_value: gemini.logo_value,
            gemini_draft_alpha_scale: gemini.alpha_scale_pct,
            gemini_draft_offset_x: gemini.offset_x,
            gemini_draft_offset_y: gemini.offset_y,
            gemini_draft_strength: gemini.strength,
            gemini_draft_size: gemini.size_px,
            gemini_draft_mx: gemini.margin_x,
            gemini_draft_my: gemini.margin_y,
            gemini_draft_rect: gemini.custom_rect,
            gemini,
            gemini_preview_handle: None,
            gemini_shader_params: None,
            gemini_report: None,
            bg_draft_tolerance: bg_remove.tolerance,
            bg_draft_feather: bg_remove.feather_px,
            bg_draft_edge_shift: bg_remove.edge_shift,
            bg_draft_blur: bg_remove.blur_radius,
            bg_draft_key_color: bg_remove.key_color,
            bg_key_hex: "#FFFFFF".to_string(),
            bg_draft_replace_color: bg_remove.replace_color,
            bg_replace_hex: "#FFFFFF".to_string(),
            bg_remove,
            bg_preview_handle: None,
            bg_model_downloaded: false,
            bg_model_downloading: false,
            bg_models_dir: String::new(),
            bg_error: None,
            wm_draft_regions: watermark.regions.clone(),
            wm_draft_strength: watermark.strength,
            wm_draft_feather: watermark.feather_px,
            wm_draft_sensitivity: watermark.sensitivity,
            collapsed_cards: BTreeSet::new(),
            watermark,
            wm_preview_handle: None,
            wm_lama_downloaded: false,
            wm_lama_downloading: false,
            wm_error: None,
            reading: ReadingViewData::default(),
            translate: TranslateViewData::default(),
            ai_auto_unload_secs,
            view_mode_popover_open: false,
            translate_overlay_open: false,
            sidebar_collapsed: false,
            image_handle,
            tile_handles,
            thumb_handles,
            canvas_pointer,
            dialog_pos,
            dialog_size,
            context_menu: None,
            app_menu_open: false,
            controls,
            config,
            debug_logs,
            dialog_field_values,
            dialog_field_strings,
        }
    }

    pub fn control(&self, control_id: &str) -> Option<&ControlStatus> {
        self.controls.iter().find(|c| c.control_id == control_id)
    }

    pub fn is_ui_locked(&self) -> bool {
        !self.ui.dialogs.is_empty()
    }

    pub fn dialog_field_text(&self, dialog_id: u64, field: &str) -> &str {
        self.dialog_field_strings.get(&(dialog_id, field.to_string())).map_or("", String::as_str)
    }

    pub fn dialog_field_bool(&self, dialog_id: u64, field: &str) -> bool {
        self.dialog_field_values.get(&(dialog_id, field.to_string())).and_then(Value::as_bool).unwrap_or(false)
    }

    /// Formats the native OS window title synchronized with Engine Core state.
    pub fn window_title(&self) -> String {
        match &self.viewer.image {
            Some(img) => {
                let has_unsaved = if self.viewer.extra_tools_open {
                    match self.viewer.extra_tool {
                        ExtraToolKind::Transform | ExtraToolKind::Crop | ExtraToolKind::Resize => {
                            self.quick_edit.is_dirty(img.width, img.height)
                        }
                        ExtraToolKind::Denoise => self.denoise.is_modified(),
                        ExtraToolKind::ColorAdjustments => self.color_adjust.is_modified(),
                        ExtraToolKind::AiBackgroundRemover => {
                            self.bg_remove.enabled
                                && !self.bg_remove.saved
                                && (self.bg_remove.engine != BgEngineKind::Onnx || self.bg_model_downloaded)
                        }
                        ExtraToolKind::AiWatermarkRemover => {
                            self.watermark.enabled
                                && !self.watermark.saved
                                && !self.wm_draft_regions.is_empty()
                                && (self.watermark.method != WatermarkMethodKind::AiInpaint || self.wm_lama_downloaded)
                        }
                        ExtraToolKind::GeminiLogoRemover => {
                            self.gemini.enabled
                                && !self.gemini.saved
                                && (self.gemini.mode == GeminiModeKind::Inpaint
                                    || self.gemini.force
                                    || !self.gemini.auto_detect
                                    || self.gemini.has_custom_params()
                                    || self.gemini_report.is_some_and(|r| r.applied))
                        }
                    }
                } else {
                    false
                };
                let dirty = if has_unsaved { " *" } else { "" };
                format!(
                    "Photon Image Viewer — {}{} ({}x{}, {}) | {:.0}% | {:.0}°",
                    img.name,
                    dirty,
                    img.width,
                    img.height,
                    img.mime_type,
                    self.viewer.zoom * 100.0,
                    self.viewer.rotation_deg
                )
            }
            None => "Photon Image Viewer".to_string(),
        }
    }
}

impl ControlLookup for UiSnapshot {
    fn control(&self, control_id: &str) -> Option<&ControlStatus> {
        self.control(control_id)
    }

    fn is_ui_locked(&self) -> bool {
        self.is_ui_locked()
    }
}

/// Quick Edit sidebar interaction messages.
#[derive(Debug, Clone)]
pub enum QuickEditMsg {
    SelectTab(QuickEditTab),
    Undo,
    Redo,
    ToggleCompare,
    ResetAll,
    ResetSection(&'static str),
    Rotate(i32),
    Flip(&'static str),
    CropForm(SizeFormEvent),
    ResizeForm(SizeFormEvent),
    SetFitMode(EditFitMode),
    SetFilter(EditResampleFilter),
    SetPadUniform(bool),
    PadTextChanged(usize, String),
    PadTextSubmit(usize),
    SetAnchor(EditAnchor9),
    SetPadTransparent(bool),
    ColorPicker(ColorPickerEvent),
    SaveCopy,
    SaveOverwrite,
}

/// Gemini Logo / Watermark Remover sidebar interaction messages.
#[derive(Debug, Clone)]
pub enum GeminiMsg {
    Undo,
    Redo,
    ToggleCompare,
    Reset,
    SetEnabled(bool),
    SetMode(GeminiModeKind),
    SetSizePreset(GeminiSizeKind),
    SetAutoDetect(bool),
    SetForce(bool),
    LogoValueChanged(u8),
    LogoValueRelease,
    AlphaScaleChanged(u16),
    AlphaScaleRelease,
    OffsetXChanged(i32),
    OffsetXRelease,
    OffsetYChanged(i32),
    OffsetYRelease,
    SetPasses(u8),
    SetAutoRegion(bool),
    SetCorner(GeminiCornerKind),
    SetShowRegion(bool),
    SetGpuPreview(bool),
    StrengthChanged(u8),
    StrengthRelease,
    SizeChanged(u32),
    SizeRelease,
    MarginXChanged(u32),
    MarginXRelease,
    MarginYChanged(u32),
    MarginYRelease,
    RectXChanged(u32),
    RectYChanged(u32),
    RectWidthChanged(u32),
    RectHeightChanged(u32),
    RectRelease,
    SaveCopy,
    SaveOverwrite,
}

/// Background Remover (`rembg`) sidebar interaction messages.
#[derive(Debug, Clone)]
pub enum BgRemoveMsg {
    Undo,
    Redo,
    ToggleCompare,
    Reset,
    SetEnabled(bool),
    SetEngine(BgEngineKind),
    SetRembgModel(RembgModelKind),
    DownloadModel,
    ModelDownloadFinished(Result<(), String>),
    DeleteModel,
    ToleranceChanged(u8),
    ToleranceRelease,
    FeatherChanged(u8),
    FeatherRelease,
    EdgeShiftChanged(i8),
    EdgeShiftRelease,
    SetContiguous(bool),
    SetInvertMask(bool),
    KeyColorPicker(ColorPickerEvent),
    SetOutputMode(BgOutputKind),
    ReplaceColorPicker(ColorPickerEvent),
    BlurRadiusChanged(u8),
    BlurRadiusRelease,
    SetPreviewMode(BgPreviewKind),
    SaveCopy,
    SaveOverwrite,
}

/// Multi-Region Watermark Remover sidebar interaction messages.
#[derive(Debug, Clone)]
pub enum WatermarkMsg {
    Undo,
    Redo,
    ToggleCompare,
    Reset,
    SetEnabled(bool),
    AddRegion,
    SelectRegion(usize),
    RemoveRegion(usize),
    ClearRegions,
    SetRegionShape(WatermarkShapeKind),
    SetMethod(WatermarkMethodKind),
    DownloadLama,
    LamaDownloadFinished(Result<(), String>),
    DeleteLama,
    StrengthChanged(u8),
    StrengthRelease,
    FeatherChanged(u8),
    FeatherRelease,
    SensitivityChanged(u8),
    SensitivityRelease,
    SetShowBoxes(bool),
    SaveCopy,
    SaveOverwrite,
}

#[derive(Debug, Clone)]
pub enum DenoiseMsg {
    Undo,
    Redo,
    ToggleCompare,
    Reset,
    AutoEstimate,
    SetMethod(DenoiseMethodKind),
    LumaChanged(u8),
    LumaRelease,
    ChromaChanged(u8),
    ChromaRelease,
    DetailChanged(u8),
    DetailRelease,
    StrengthChanged(u8),
    StrengthRelease,
    SaveCopy,
    SaveOverwrite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorAdjustField {
    Exposure,
    Brightness,
    Contrast,
    Gamma,
    Highlights,
    Shadows,
    Hue,
    Saturation,
    Value,
    Vibrance,
    Temperature,
    Tint,
}

impl ColorAdjustField {
    pub const fn param_key(self) -> &'static str {
        match self {
            Self::Exposure => "exposure",
            Self::Brightness => "brightness",
            Self::Contrast => "contrast",
            Self::Gamma => "gamma",
            Self::Highlights => "highlights",
            Self::Shadows => "shadows",
            Self::Hue => "hue",
            Self::Saturation => "saturation",
            Self::Value => "value",
            Self::Vibrance => "vibrance",
            Self::Temperature => "temperature",
            Self::Tint => "tint",
        }
    }

    pub const fn bounds(self) -> (i16, i16) {
        match self {
            Self::Hue => (-180, 180),
            _ => (-100, 100),
        }
    }
}

#[derive(Debug, Clone)]
pub enum ColorAdjustMsg {
    Undo,
    Redo,
    ToggleCompare,
    SetEnabled(bool),
    Reset,
    ApplyPreset(ColorAdjustPreset),
    FieldChanged(ColorAdjustField, i16),
    FieldRelease(ColorAdjustField),
    SaveCopy,
    SaveOverwrite,
}

#[derive(Debug, Clone)]
pub enum ViewModeMsg {
    TogglePopover,
    ClosePopover,
    SetMode(ViewMode),
    SetRtl(bool),
    SetCoverSeparate(bool),
    SetPageGap(u16),
    SetManhwaFit(ManhwaFitMode),
}

#[derive(Debug, Clone)]
pub enum TranslateMsg {
    SetEngine(OcrEngine),
    SetSourceLang(String),
    SetTargetLang(String),
    SetOcrOnly(bool),
    ToggleTranslucent,
    WarmUp,
    WarmUpFinished(Result<(), String>),
    DownloadModel,
    DownloadFinished(Result<(), String>),
    ScanActivePage,
    DragStart(Point),
    DragMove(Point),
    DragEnd,
    OcrFinished { path: PathBuf, replace_all: bool, outcome: Result<Vec<TranslationBlock>, String> },
    SaveSidecar,
    ClearPage,
}

/// Messages produced by pure UI components and runtime subscriptions.
#[derive(Debug, Clone)]
pub enum UiMessage {
    ToggleWidgetCard(String),
    ViewMode(ViewModeMsg),
    ToggleTranslateOverlay,
    Translate(TranslateMsg),
    Kit(KitEvent),
    QuickEdit(QuickEditMsg),
    Denoise(DenoiseMsg),
    ColorAdjust(ColorAdjustMsg),
    Gemini(GeminiMsg),
    BgRemove(BgRemoveMsg),
    Watermark(WatermarkMsg),
    SelectPlaylist { window_id: u64, index: usize },
    OpenContextMenu,
    ToggleAppMenu,
    ToggleExtraTools,
    SelectExtraTool(ExtraToolKind),
    ToggleSidebarCollapse,
    DockSelectExtraTool(ExtraToolKind),
    DockSelectTranslate,
    SidebarResizeStart,
    ShortcutPressed { action: ShortcutAction, repeat: bool },
    AutoHidePointerMove(Point),
    AutoHidePointerExit,
    CanvasScroll(mouse::ScrollDelta),
    ScrollbarSeek(f32),
    FilmstripScroll(mouse::ScrollDelta),
    CanvasDragStart,
    CanvasPointerMove(Point),
    CanvasPointerExit,
    CanvasDragEnd,
    DialogLivePreviewToggled { window_id: u64, dialog_id: u64, enabled: bool },
    DialogCancel { window_id: u64, dialog_id: u64 },
    GlobalPointerMove(Point),
    GlobalPointerReleased,
    DismissNotices { window_id: u64 },
    FilePicked(SystemDialogResult),
    OpenWithDone(Result<(), String>),
    SlideshowTick,
    RpcWakeReady(mpsc::Sender<u64>),
    EngineUpdated(u64),
    WindowOpened(window::Id),
    WindowResized(window::Id, Size),
    WindowMaximized(bool),
    WindowRescaled(window::Id),
    SystemScaleChanged(f32),
    WindowChrome(window::Id, photon_image_viewer_ui_iced_kit::WindowChromeEvent),
    WindowClosed(window::Id),
    FrameTick,
    DebugScreenshotDone(photon_image_viewer_ui_iced_kit::DebugScreenshotOutcome),
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use photon_image_viewer_engine::{CommandInvocation, Session};
    use serde_json::json;

    use super::UiSnapshot;

    #[test]
    fn ui_snapshot_locks_background_while_modal_dialog_is_open() -> Result<(), Box<dyn std::error::Error>> {
        let mut session = Session::viewer();
        let empty = BTreeMap::new();
        assert!(!UiSnapshot::from_session(&session, None, BTreeMap::new(), &empty, None, None, None).is_ui_locked());

        let _ = session
            .execute(CommandInvocation::new("ui.control.trigger", json!({ "control_id": "viewer.settings" })))?;
        assert!(UiSnapshot::from_session(&session, None, BTreeMap::new(), &empty, None, None, None).is_ui_locked());

        let _ = session.execute(CommandInvocation::new("ui.dialog.cancel", json!({})))?;
        assert!(!UiSnapshot::from_session(&session, None, BTreeMap::new(), &empty, None, None, None).is_ui_locked());
        Ok(())
    }
}
