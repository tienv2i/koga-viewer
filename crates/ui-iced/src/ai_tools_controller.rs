//! Local controller (`L6`) for Background Remover (`rembg`) and Multi-Region Watermark Remover:
//! manages smooth slider/color drafts, interactive Canvas watermark box dragging, and cached GPU previews.

use std::path::Path;
use std::sync::Arc;

use iced::Point;
use iced::widget::image::Handle;
use photon_image_viewer_engine::{
    BgEngineKind, BgRemoveParams, BgRemoveState, CommandInvocation, ExtraToolKind, RembgModel, ViewerState,
    WatermarkMethodKind, WatermarkRegion, WatermarkRegionSpec, WatermarkRemoveParams, WatermarkState,
    delete_lama_model, delete_onnx_model, is_lama_model_downloaded, is_onnx_model_downloaded, onnx_models_display_dir,
    remove_background_rgba, remove_watermarks_rgba,
};
use photon_image_viewer_ui_iced_kit::quick_edit_kit::ColorPickerEvent;
use photon_image_viewer_ui_kit::{
    CropDragHandle, SizeLocks, apply_crop_drag, format_hex_rgb, hit_test_crop_handle, parse_hex_rgba,
};
use serde_json::json;

use crate::preview_worker::LatestWinsWorker;
use crate::snapshot::{BgRemoveMsg, UiSnapshot, WatermarkMsg};

#[derive(Clone, Debug, PartialEq, Eq)]
struct BgCacheKey {
    generation: u64,
    params: BgRemoveParams,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WmCacheKey {
    generation: u64,
    params: WatermarkRemoveParams,
}

struct BgJob {
    generation: u64,
    width: u32,
    height: u32,
    rgba: Arc<Vec<u8>>,
    params: BgRemoveParams,
}

struct BgResult {
    generation: u64,
    width: u32,
    height: u32,
    outcome: Result<Vec<u8>, String>,
}

struct WmJob {
    generation: u64,
    width: u32,
    height: u32,
    rgba: Arc<Vec<u8>>,
    params: WatermarkRemoveParams,
}

struct WmResult {
    generation: u64,
    width: u32,
    height: u32,
    outcome: Result<Vec<u8>, String>,
}

fn scale_radius_u8(px: u8, scale: f64) -> u8 {
    if px == 0 {
        return 0;
    }
    ((f64::from(px) * scale).round() as u8).max(1)
}

fn scale_radius_i8(px: i8, scale: f64) -> i8 {
    if px == 0 {
        return 0;
    }
    let mag = ((f64::from(px.unsigned_abs()) * scale).round() as i8).max(1);
    if px < 0 { -mag } else { mag }
}

pub enum AiToolAction {
    None,
    Dispatch(String, CommandInvocation),
    OpenSaveCopyDialog { suggested_path: String, format: String, target: AiSaveTarget },
    DownloadOnnxModel(RembgModel),
    DownloadLamaModel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiSaveTarget {
    BgRemove,
    Watermark,
}

pub struct AiToolsController {
    pub model_downloaded: bool,
    pub model_downloading: bool,
    pub models_dir: String,
    pub bg_error: Option<String>,
    pub lama_downloaded: bool,
    pub lama_downloading: bool,
    pub wm_error: Option<String>,
    pub compare_original: bool,
    pub pending_save_target: Option<AiSaveTarget>,
    // Background Remover drafts
    pub bg_draft_tolerance: u8,
    pub bg_draft_feather: u8,
    pub bg_draft_edge_shift: i8,
    pub bg_draft_blur: u8,
    pub bg_draft_key_color: [u8; 4],
    pub bg_key_hex: String,
    pub bg_draft_replace_color: [u8; 4],
    pub bg_replace_hex: String,
    // Watermark Remover drafts + interactive canvas box drag
    pub wm_draft_regions: Vec<WatermarkRegionSpec>,
    pub wm_draft_strength: u8,
    pub wm_draft_feather: u8,
    pub wm_draft_sensitivity: u8,
    pub wm_hover_handle: Option<CropDragHandle>,
    active_wm_drag: Option<(usize, CropDragHandle)>,
    wm_drag_start: Point,
    wm_drag_initial: [u32; 4],
    // Caches & latest-wins background workers
    last_image_gen: u64,
    last_bg_synced: BgRemoveState,
    last_wm_synced: WatermarkState,
    bg_key: Option<BgCacheKey>,
    bg_preview: Option<Handle>,
    bg_worker: LatestWinsWorker<BgJob, BgResult>,
    wm_key: Option<WmCacheKey>,
    wm_preview: Option<Handle>,
    wm_worker: LatestWinsWorker<WmJob, WmResult>,
}

impl AiToolsController {
    pub fn new(wake_fn: Arc<dyn Fn() + Send + Sync>) -> Self {
        let bg_worker = LatestWinsWorker::new(Arc::clone(&wake_fn), |job: BgJob| {
            let outcome = remove_background_rgba(job.width, job.height, job.rgba.as_ref().clone(), &job.params)
                .map_err(|e| e.to_string());
            BgResult { generation: job.generation, width: job.width, height: job.height, outcome }
        });
        let wm_worker = LatestWinsWorker::new(wake_fn, |job: WmJob| {
            let outcome = remove_watermarks_rgba(job.width, job.height, job.rgba.as_ref().clone(), &job.params)
                .map_err(|e| e.to_string());
            WmResult { generation: job.generation, width: job.width, height: job.height, outcome }
        });
        Self {
            model_downloaded: is_onnx_model_downloaded(RembgModel::default()),
            model_downloading: false,
            models_dir: onnx_models_display_dir(),
            bg_error: None,
            lama_downloaded: is_lama_model_downloaded(),
            lama_downloading: false,
            wm_error: None,
            compare_original: false,
            pending_save_target: None,
            bg_draft_tolerance: 28,
            bg_draft_feather: 2,
            bg_draft_edge_shift: 0,
            bg_draft_blur: 10,
            bg_draft_key_color: [255, 255, 255, 255],
            bg_key_hex: "#FFFFFF".to_string(),
            bg_draft_replace_color: [255, 255, 255, 255],
            bg_replace_hex: "#FFFFFF".to_string(),
            wm_draft_regions: Vec::new(),
            wm_draft_strength: 100,
            wm_draft_feather: 4,
            wm_draft_sensitivity: 55,
            wm_hover_handle: None,
            active_wm_drag: None,
            wm_drag_start: Point::ORIGIN,
            wm_drag_initial: [0, 0, 1, 1],
            last_image_gen: 0,
            last_bg_synced: BgRemoveState::default(),
            last_wm_synced: WatermarkState::default(),
            bg_key: None,
            bg_preview: None,
            bg_worker,
            wm_key: None,
            wm_preview: None,
            wm_worker,
        }
    }
    pub fn is_wm_dragging(&self) -> bool {
        self.active_wm_drag.is_some()
    }

    pub fn sync_into_snapshot(&mut self, snap: &mut UiSnapshot) {
        if let Some(img) = &snap.viewer.image {
            let gen_changed = img.generation != self.last_image_gen;
            let bg_changed = snap.bg_remove != self.last_bg_synced;
            let wm_changed = snap.watermark != self.last_wm_synced;
            if gen_changed {
                self.last_image_gen = img.generation;
                self.compare_original = false;
                self.active_wm_drag = None;
                self.wm_hover_handle = None;
                self.bg_key = None;
                self.bg_preview = None;
                self.bg_worker.clear();
                self.wm_key = None;
                self.wm_preview = None;
                self.wm_worker.clear();
            }
            if gen_changed || bg_changed {
                self.last_bg_synced = snap.bg_remove.clone();
                self.model_downloaded = is_onnx_model_downloaded(snap.bg_remove.rembg_model.to_codec());
                self.bg_draft_tolerance = snap.bg_remove.tolerance;
                self.bg_draft_feather = snap.bg_remove.feather_px;
                self.bg_draft_edge_shift = snap.bg_remove.edge_shift;
                self.bg_draft_blur = snap.bg_remove.blur_radius;
                self.bg_draft_key_color = snap.bg_remove.key_color;
                self.bg_key_hex = format_hex_rgb(self.bg_draft_key_color);
                self.bg_draft_replace_color = snap.bg_remove.replace_color;
                self.bg_replace_hex = format_hex_rgb(self.bg_draft_replace_color);
            }
            if gen_changed || wm_changed {
                self.last_wm_synced = snap.watermark.clone();
                self.lama_downloaded = is_lama_model_downloaded();
                self.wm_draft_regions = snap.watermark.regions.clone();
                self.wm_draft_strength = snap.watermark.strength;
                self.wm_draft_feather = snap.watermark.feather_px;
                self.wm_draft_sensitivity = snap.watermark.sensitivity;
            }
            self.refresh_bg_preview(&snap.viewer, &snap.bg_remove);
            self.refresh_wm_preview(&snap.viewer, &snap.watermark);
        } else {
            self.last_image_gen = 0;
            self.bg_key = None;
            self.bg_preview = None;
            self.bg_worker.clear();
            self.bg_error = None;
            self.wm_key = None;
            self.wm_preview = None;
            self.wm_worker.clear();
            self.active_wm_drag = None;
            self.wm_hover_handle = None;
        }

        snap.bg_model_downloaded = self.model_downloaded;
        snap.bg_model_downloading = self.model_downloading;
        snap.bg_models_dir = self.models_dir.clone();
        snap.bg_error = self.bg_error.clone();
        snap.wm_lama_downloaded = self.lama_downloaded;
        snap.wm_lama_downloading = self.lama_downloading;
        snap.wm_error = self.wm_error.clone();
        snap.bg_draft_tolerance = self.bg_draft_tolerance;
        snap.bg_draft_feather = self.bg_draft_feather;
        snap.bg_draft_edge_shift = self.bg_draft_edge_shift;
        snap.bg_draft_blur = self.bg_draft_blur;
        snap.bg_draft_key_color = self.bg_draft_key_color;
        snap.bg_key_hex = self.bg_key_hex.clone();
        snap.bg_draft_replace_color = self.bg_draft_replace_color;
        snap.bg_replace_hex = self.bg_replace_hex.clone();
        snap.wm_draft_regions = self.wm_draft_regions.clone();
        snap.wm_draft_strength = self.wm_draft_strength;
        snap.wm_draft_feather = self.wm_draft_feather;
        snap.wm_draft_sensitivity = self.wm_draft_sensitivity;
        if snap.viewer.extra_tools_open && snap.viewer.extra_tool == ExtraToolKind::AiWatermarkRemover {
            snap.crop_hover_handle = self.active_wm_drag.map(|(_, h)| h).or(self.wm_hover_handle);
        }
        if snap.viewer.extra_tools_open
            && matches!(snap.viewer.extra_tool, ExtraToolKind::AiBackgroundRemover | ExtraToolKind::AiWatermarkRemover)
        {
            snap.compare_original = self.compare_original;
        }
        snap.bg_preview_handle = if self.compare_original { None } else { self.bg_preview.clone() };
        snap.wm_preview_handle = if self.compare_original { None } else { self.wm_preview.clone() };
    }

    fn refresh_bg_preview(&mut self, viewer: &ViewerState, bg: &BgRemoveState) {
        let Some(img) = &viewer.image else {
            self.bg_key = None;
            self.bg_preview = None;
            self.bg_worker.clear();
            return;
        };
        if !viewer.extra_tools_open
            || viewer.extra_tool != ExtraToolKind::AiBackgroundRemover
            || !bg.enabled
            || bg.preview_baked
        {
            self.bg_key = None;
            self.bg_preview = None;
            self.bg_worker.clear();
            self.bg_error = None;
            return;
        }
        if bg.engine == BgEngineKind::Onnx && !self.model_downloaded {
            self.bg_key = None;
            self.bg_preview = None;
            self.bg_worker.clear();
            return;
        }
        if let Some(done) = self.bg_worker.take_completed()
            && done.generation == img.generation
        {
            match done.outcome {
                Ok(out) => {
                    self.bg_preview = Some(Handle::from_rgba(done.width, done.height, out));
                    self.bg_error = None;
                }
                Err(err) => {
                    self.bg_preview = None;
                    self.bg_error = Some(err);
                }
            }
        }
        let mut live = bg.to_params();
        live.tolerance = self.bg_draft_tolerance;
        live.feather_px = self.bg_draft_feather;
        live.edge_shift = self.bg_draft_edge_shift;
        live.blur_radius = self.bg_draft_blur;
        live.key_color = self.bg_draft_key_color;
        live.replace_color = self.bg_draft_replace_color;

        let key = BgCacheKey { generation: img.generation, params: live.clone() };
        if self.bg_key.as_ref() == Some(&key) {
            return;
        }
        let ov_w = img.overview_width.max(1);
        let ov_h = img.overview_height.max(1);
        let scale = (f64::from(ov_w) / f64::from(img.width.max(1)))
            .min(f64::from(ov_h) / f64::from(img.height.max(1)))
            .min(1.0);
        let mut ov_params = live;
        ov_params.feather_px = scale_radius_u8(ov_params.feather_px, scale);
        ov_params.edge_shift = scale_radius_i8(ov_params.edge_shift, scale);
        ov_params.blur_radius = scale_radius_u8(ov_params.blur_radius, scale);

        self.bg_key = Some(key);
        self.bg_worker.submit(BgJob {
            generation: img.generation,
            width: ov_w,
            height: ov_h,
            rgba: Arc::clone(&img.rgba8),
            params: ov_params,
        });
    }

    fn refresh_wm_preview(&mut self, viewer: &ViewerState, wm: &WatermarkState) {
        let Some(img) = &viewer.image else {
            self.wm_key = None;
            self.wm_preview = None;
            self.wm_worker.clear();
            return;
        };
        if !viewer.extra_tools_open
            || viewer.extra_tool != ExtraToolKind::AiWatermarkRemover
            || !wm.enabled
            || wm.preview_baked
            || self.wm_draft_regions.is_empty()
        {
            self.wm_key = None;
            self.wm_preview = None;
            self.wm_worker.clear();
            self.wm_error = None;
            return;
        }
        if wm.method == WatermarkMethodKind::AiInpaint && !self.lama_downloaded {
            self.wm_key = None;
            self.wm_preview = None;
            self.wm_worker.clear();
            return;
        }
        if let Some(done) = self.wm_worker.take_completed()
            && done.generation == img.generation
        {
            match done.outcome {
                Ok(out) => {
                    self.wm_preview = Some(Handle::from_rgba(done.width, done.height, out));
                    self.wm_error = None;
                }
                Err(err) => {
                    self.wm_preview = None;
                    self.wm_error = Some(err);
                }
            }
        }
        let mut live = wm.to_params();
        live.regions = self.wm_draft_regions.iter().copied().map(WatermarkRegion::from).collect();
        live.strength = self.wm_draft_strength;
        live.feather_px = self.wm_draft_feather;
        live.sensitivity = self.wm_draft_sensitivity;

        let key = WmCacheKey { generation: img.generation, params: live.clone() };
        if self.wm_key.as_ref() == Some(&key) {
            return;
        }
        let ov_w = img.overview_width.max(1);
        let ov_h = img.overview_height.max(1);
        let sx = f64::from(ov_w) / f64::from(img.width.max(1));
        let sy = f64::from(ov_h) / f64::from(img.height.max(1));
        let scale = sx.min(sy).min(1.0);
        let mut ov_params = live;
        ov_params.feather_px = scale_radius_u8(ov_params.feather_px, scale);
        for r in &mut ov_params.regions {
            r.x = (f64::from(r.x) * sx).round() as u32;
            r.y = (f64::from(r.y) * sy).round() as u32;
            r.width = ((f64::from(r.width) * sx).round() as u32).max(2);
            r.height = ((f64::from(r.height) * sy).round() as u32).max(2);
        }
        self.wm_key = Some(key);
        self.wm_worker.submit(WmJob {
            generation: img.generation,
            width: ov_w,
            height: ov_h,
            rgba: Arc::clone(&img.rgba8),
            params: ov_params,
        });
    }

    fn active_wm_screen_rect(
        &self,
        snap: &UiSnapshot,
        canvas_size: [f32; 2],
    ) -> Option<(usize, [f32; 4], f32, u32, u32)> {
        if !snap.viewer.extra_tools_open
            || snap.viewer.extra_tool != ExtraToolKind::AiWatermarkRemover
            || !snap.watermark.show_boxes
            || self.compare_original
        {
            return None;
        }
        let img = snap.viewer.image.as_ref()?;
        let idx = snap.watermark.selected_index?;
        let reg = self.wm_draft_regions.get(idx)?;
        let zoom = snap.viewer.effective_zoom(canvas_size[0], canvas_size[1]);
        let draw_w = img.width as f32 * zoom;
        let draw_h = img.height as f32 * zoom;
        let img_x = (canvas_size[0] - draw_w) * 0.5 + snap.viewer.pan[0];
        let img_y = (canvas_size[1] - draw_h) * 0.5 + snap.viewer.pan[1];
        let rect = [
            img_x + reg.x as f32 * zoom,
            img_y + reg.y as f32 * zoom,
            (reg.width as f32 * zoom).max(4.0),
            (reg.height as f32 * zoom).max(4.0),
        ];
        Some((idx, rect, zoom, img.width, img.height))
    }

    pub fn on_canvas_hover(&mut self, pos: Point, snap: &UiSnapshot, canvas_size: [f32; 2]) {
        if self.active_wm_drag.is_some() {
            return;
        }
        self.wm_hover_handle = self
            .active_wm_screen_rect(snap, canvas_size)
            .and_then(|(_, rect, _, _, _)| hit_test_crop_handle([pos.x, pos.y], rect, 10.0));
    }

    pub fn try_begin_wm_drag(&mut self, pos: Point, snap: &UiSnapshot, canvas_size: [f32; 2]) -> bool {
        let Some((idx, rect, _, _, _)) = self.active_wm_screen_rect(snap, canvas_size) else {
            return false;
        };
        let Some(handle) = hit_test_crop_handle([pos.x, pos.y], rect, 10.0) else {
            return false;
        };
        let Some(reg) = self.wm_draft_regions.get(idx) else {
            return false;
        };
        self.active_wm_drag = Some((idx, handle));
        self.wm_hover_handle = Some(handle);
        self.wm_drag_start = pos;
        self.wm_drag_initial = [reg.x, reg.y, reg.width, reg.height];
        true
    }

    pub fn update_wm_drag(&mut self, pos: Point, snap: &UiSnapshot, canvas_size: [f32; 2]) -> bool {
        let Some((idx, handle)) = self.active_wm_drag else {
            return false;
        };
        let Some((_, _, zoom, iw, ih)) = self.active_wm_screen_rect(snap, canvas_size) else {
            return false;
        };
        let dx = (pos.x - self.wm_drag_start.x) / zoom.max(0.01);
        let dy = (pos.y - self.wm_drag_start.y) / zoom.max(0.01);
        let [nx, ny, nw, nh] =
            apply_crop_drag(self.wm_drag_initial, handle, [dx, dy], [iw, ih], SizeLocks::none(), 1.0);
        if let Some(reg) = self.wm_draft_regions.get_mut(idx) {
            reg.x = nx;
            reg.y = ny;
            reg.width = nw;
            reg.height = nh;
            return true;
        }
        false
    }

    pub fn finish_wm_drag(&mut self) -> Option<CommandInvocation> {
        let (idx, _) = self.active_wm_drag.take()?;
        let reg = self.wm_draft_regions.get(idx)?;
        Some(CommandInvocation::new(
            "viewer.watermark.updateRegion",
            json!({ "index": idx, "x": reg.x, "y": reg.y, "width": reg.width, "height": reg.height }),
        ))
    }

    pub fn handle_bg_message(&mut self, msg: BgRemoveMsg, snap: &UiSnapshot) -> AiToolAction {
        if let BgRemoveMsg::ModelDownloadFinished(res) = msg {
            self.model_downloading = false;
            self.model_downloaded = is_onnx_model_downloaded(snap.bg_remove.rembg_model.to_codec());
            match res {
                Ok(()) => {
                    self.bg_error = None;
                    self.bg_key = None;
                }
                Err(err) => {
                    self.bg_error = Some(err);
                }
            }
            return AiToolAction::None;
        }
        let Some(img) = &snap.viewer.image else {
            return AiToolAction::None;
        };
        match msg {
            BgRemoveMsg::Undo => {
                AiToolAction::Dispatch("bg.undo".to_string(), CommandInvocation::new("engine.history.undo", json!({})))
            }
            BgRemoveMsg::Redo => {
                AiToolAction::Dispatch("bg.redo".to_string(), CommandInvocation::new("engine.history.redo", json!({})))
            }
            BgRemoveMsg::ToggleCompare => {
                self.compare_original = !self.compare_original;
                AiToolAction::None
            }
            BgRemoveMsg::Reset => {
                AiToolAction::Dispatch("bg.reset".to_string(), CommandInvocation::new("viewer.bg.reset", json!({})))
            }
            BgRemoveMsg::SetEnabled(v) => AiToolAction::Dispatch(
                "bg.enable".to_string(),
                CommandInvocation::new("viewer.bg.setParams", json!({ "enabled": v })),
            ),
            BgRemoveMsg::SetEngine(e) => AiToolAction::Dispatch(
                "bg.engine".to_string(),
                CommandInvocation::new("viewer.bg.setParams", json!({ "engine": e.as_str() })),
            ),
            BgRemoveMsg::SetRembgModel(m) => {
                self.model_downloaded = is_onnx_model_downloaded(m.to_codec());
                self.bg_error = None;
                AiToolAction::Dispatch(
                    "bg.model".to_string(),
                    CommandInvocation::new("viewer.bg.setParams", json!({ "rembg_model": m.as_str() })),
                )
            }
            BgRemoveMsg::DownloadModel => {
                if self.model_downloading {
                    return AiToolAction::None;
                }
                self.model_downloading = true;
                self.bg_error = None;
                AiToolAction::DownloadOnnxModel(snap.bg_remove.rembg_model.to_codec())
            }
            BgRemoveMsg::ModelDownloadFinished(_) => AiToolAction::None,
            BgRemoveMsg::DeleteModel => {
                if !self.model_downloading {
                    let model = snap.bg_remove.rembg_model.to_codec();
                    if let Err(err) = delete_onnx_model(model) {
                        self.bg_error = Some(err.to_string());
                    } else {
                        self.bg_error = None;
                    }
                    self.model_downloaded = is_onnx_model_downloaded(model);
                    self.bg_key = None;
                    self.bg_preview = None;
                }
                AiToolAction::None
            }
            BgRemoveMsg::ToleranceChanged(v) => {
                self.bg_draft_tolerance = v;
                AiToolAction::None
            }
            BgRemoveMsg::ToleranceRelease => AiToolAction::Dispatch(
                "bg.tolerance".to_string(),
                CommandInvocation::new("viewer.bg.setParams", json!({ "tolerance": self.bg_draft_tolerance })),
            ),
            BgRemoveMsg::FeatherChanged(v) => {
                self.bg_draft_feather = v;
                AiToolAction::None
            }
            BgRemoveMsg::FeatherRelease => AiToolAction::Dispatch(
                "bg.feather".to_string(),
                CommandInvocation::new("viewer.bg.setParams", json!({ "feather_px": self.bg_draft_feather })),
            ),
            BgRemoveMsg::EdgeShiftChanged(v) => {
                self.bg_draft_edge_shift = v;
                AiToolAction::None
            }
            BgRemoveMsg::EdgeShiftRelease => AiToolAction::Dispatch(
                "bg.edge_shift".to_string(),
                CommandInvocation::new("viewer.bg.setParams", json!({ "edge_shift": self.bg_draft_edge_shift })),
            ),
            BgRemoveMsg::SetContiguous(v) => AiToolAction::Dispatch(
                "bg.contiguous".to_string(),
                CommandInvocation::new("viewer.bg.setParams", json!({ "contiguous": v })),
            ),
            BgRemoveMsg::SetInvertMask(v) => AiToolAction::Dispatch(
                "bg.invert".to_string(),
                CommandInvocation::new("viewer.bg.setParams", json!({ "invert_mask": v })),
            ),
            BgRemoveMsg::KeyColorPicker(ev) => {
                apply_bg_color_picker(ev, &mut self.bg_draft_key_color, &mut self.bg_key_hex, "key_color")
            }
            BgRemoveMsg::SetOutputMode(m) => AiToolAction::Dispatch(
                "bg.output".to_string(),
                CommandInvocation::new("viewer.bg.setParams", json!({ "output_mode": m.as_str() })),
            ),
            BgRemoveMsg::ReplaceColorPicker(ev) => {
                apply_bg_color_picker(ev, &mut self.bg_draft_replace_color, &mut self.bg_replace_hex, "replace_color")
            }
            BgRemoveMsg::BlurRadiusChanged(v) => {
                self.bg_draft_blur = v;
                AiToolAction::None
            }
            BgRemoveMsg::BlurRadiusRelease => AiToolAction::Dispatch(
                "bg.blur".to_string(),
                CommandInvocation::new("viewer.bg.setParams", json!({ "blur_radius": self.bg_draft_blur })),
            ),
            BgRemoveMsg::SetPreviewMode(m) => AiToolAction::Dispatch(
                "bg.preview".to_string(),
                CommandInvocation::new("viewer.bg.setParams", json!({ "preview_mode": m.as_str() })),
            ),
            BgRemoveMsg::SaveCopy => suggested_ai_save(&img.path, "nobg", true, AiSaveTarget::BgRemove),
            BgRemoveMsg::SaveOverwrite => {
                AiToolAction::Dispatch("bg.save".to_string(), CommandInvocation::new("viewer.bg.save", json!({})))
            }
        }
    }

    pub fn handle_wm_message(&mut self, msg: WatermarkMsg, snap: &UiSnapshot) -> AiToolAction {
        if let WatermarkMsg::LamaDownloadFinished(res) = msg {
            self.lama_downloading = false;
            self.lama_downloaded = is_lama_model_downloaded();
            match res {
                Ok(()) => {
                    self.wm_error = None;
                    self.wm_key = None;
                }
                Err(err) => {
                    self.wm_error = Some(err);
                }
            }
            return AiToolAction::None;
        }
        let Some(img) = &snap.viewer.image else {
            return AiToolAction::None;
        };
        match msg {
            WatermarkMsg::Undo => {
                AiToolAction::Dispatch("wm.undo".to_string(), CommandInvocation::new("engine.history.undo", json!({})))
            }
            WatermarkMsg::Redo => {
                AiToolAction::Dispatch("wm.redo".to_string(), CommandInvocation::new("engine.history.redo", json!({})))
            }
            WatermarkMsg::ToggleCompare => {
                self.compare_original = !self.compare_original;
                AiToolAction::None
            }
            WatermarkMsg::Reset => AiToolAction::Dispatch(
                "wm.reset".to_string(),
                CommandInvocation::new("viewer.watermark.reset", json!({})),
            ),
            WatermarkMsg::SetEnabled(v) => AiToolAction::Dispatch(
                "wm.enable".to_string(),
                CommandInvocation::new("viewer.watermark.setParams", json!({ "enabled": v })),
            ),
            WatermarkMsg::AddRegion => AiToolAction::Dispatch(
                "wm.add".to_string(),
                CommandInvocation::new("viewer.watermark.addRegion", json!({})),
            ),
            WatermarkMsg::SelectRegion(idx) => AiToolAction::Dispatch(
                "wm.select".to_string(),
                CommandInvocation::new("viewer.watermark.setParams", json!({ "selected_index": idx })),
            ),
            WatermarkMsg::RemoveRegion(idx) => AiToolAction::Dispatch(
                "wm.remove".to_string(),
                CommandInvocation::new("viewer.watermark.removeRegion", json!({ "index": idx })),
            ),
            WatermarkMsg::ClearRegions => AiToolAction::Dispatch(
                "wm.clear".to_string(),
                CommandInvocation::new("viewer.watermark.clearRegions", json!({})),
            ),
            WatermarkMsg::SetRegionShape(shape) => {
                if let Some(idx) = snap.watermark.selected_index {
                    AiToolAction::Dispatch(
                        "wm.shape".to_string(),
                        CommandInvocation::new(
                            "viewer.watermark.updateRegion",
                            json!({ "index": idx, "shape": shape.as_str() }),
                        ),
                    )
                } else {
                    AiToolAction::None
                }
            }
            WatermarkMsg::SetMethod(m) => {
                self.lama_downloaded = is_lama_model_downloaded();
                self.wm_error = None;
                AiToolAction::Dispatch(
                    "wm.method".to_string(),
                    CommandInvocation::new("viewer.watermark.setParams", json!({ "method": m.as_str() })),
                )
            }
            WatermarkMsg::DownloadLama => {
                if self.lama_downloading {
                    return AiToolAction::None;
                }
                self.lama_downloading = true;
                self.wm_error = None;
                AiToolAction::DownloadLamaModel
            }
            WatermarkMsg::LamaDownloadFinished(_) => AiToolAction::None,
            WatermarkMsg::DeleteLama => {
                if !self.lama_downloading {
                    if let Err(err) = delete_lama_model() {
                        self.wm_error = Some(err.to_string());
                    } else {
                        self.wm_error = None;
                    }
                    self.lama_downloaded = is_lama_model_downloaded();
                    self.wm_key = None;
                    self.wm_preview = None;
                }
                AiToolAction::None
            }
            WatermarkMsg::StrengthChanged(v) => {
                self.wm_draft_strength = v;
                AiToolAction::None
            }
            WatermarkMsg::StrengthRelease => AiToolAction::Dispatch(
                "wm.strength".to_string(),
                CommandInvocation::new("viewer.watermark.setParams", json!({ "strength": self.wm_draft_strength })),
            ),
            WatermarkMsg::FeatherChanged(v) => {
                self.wm_draft_feather = v;
                AiToolAction::None
            }
            WatermarkMsg::FeatherRelease => AiToolAction::Dispatch(
                "wm.feather".to_string(),
                CommandInvocation::new("viewer.watermark.setParams", json!({ "feather_px": self.wm_draft_feather })),
            ),
            WatermarkMsg::SensitivityChanged(v) => {
                self.wm_draft_sensitivity = v;
                AiToolAction::None
            }
            WatermarkMsg::SensitivityRelease => AiToolAction::Dispatch(
                "wm.sensitivity".to_string(),
                CommandInvocation::new(
                    "viewer.watermark.setParams",
                    json!({ "sensitivity": self.wm_draft_sensitivity }),
                ),
            ),
            WatermarkMsg::SetShowBoxes(v) => AiToolAction::Dispatch(
                "wm.boxes".to_string(),
                CommandInvocation::new("viewer.watermark.setParams", json!({ "show_boxes": v })),
            ),
            WatermarkMsg::SaveCopy => suggested_ai_save(&img.path, "clean", false, AiSaveTarget::Watermark),
            WatermarkMsg::SaveOverwrite => AiToolAction::Dispatch(
                "wm.save".to_string(),
                CommandInvocation::new("viewer.watermark.save", json!({})),
            ),
        }
    }
}

fn apply_bg_color_picker(
    ev: ColorPickerEvent,
    color: &mut [u8; 4],
    hex: &mut String,
    field: &'static str,
) -> AiToolAction {
    match ev {
        ColorPickerEvent::HexChanged(raw) => {
            *hex = raw;
            AiToolAction::None
        }
        ColorPickerEvent::HexSubmit => {
            if let Some(rgba) = parse_hex_rgba(hex) {
                *color = rgba;
                *hex = format_hex_rgb(rgba);
                AiToolAction::Dispatch(
                    format!("bg.{field}"),
                    CommandInvocation::new("viewer.bg.setParams", json!({ field: rgba })),
                )
            } else {
                *hex = format_hex_rgb(*color);
                AiToolAction::None
            }
        }
        ColorPickerEvent::ChannelChanged(idx, val) => {
            if idx < 3 {
                color[idx] = val;
                color[3] = 255;
                *hex = format_hex_rgb(*color);
            }
            AiToolAction::None
        }
        ColorPickerEvent::ChannelRelease => AiToolAction::Dispatch(
            format!("bg.{field}"),
            CommandInvocation::new("viewer.bg.setParams", json!({ field: *color })),
        ),
        ColorPickerEvent::PickSwatch(rgba) => {
            *color = rgba;
            *hex = format_hex_rgb(rgba);
            AiToolAction::Dispatch(
                format!("bg.{field}"),
                CommandInvocation::new("viewer.bg.setParams", json!({ field: rgba })),
            )
        }
    }
}

fn suggested_ai_save(path: &Path, suffix: &str, force_png: bool, target: AiSaveTarget) -> AiToolAction {
    let ext = if force_png {
        "png".to_string()
    } else {
        path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase()
    };
    let fmt = match ext.as_str() {
        "jpg" | "jpeg" => "jpeg",
        "webp" => "webp",
        "bmp" => "bmp",
        "tif" | "tiff" => "tiff",
        _ => "png",
    };
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
    let name = format!("{stem}-{suffix}.{ext}");
    let suggested = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(name).to_string_lossy().into_owned(),
        _ => name,
    };
    AiToolAction::OpenSaveCopyDialog { suggested_path: suggested, format: fmt.to_string(), target }
}
