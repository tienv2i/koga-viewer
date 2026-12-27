//! Local Quick Edit & Gemini Dewatermark controller (`L6`): manages non-destructive form drafts,
//! interactive canvas crop dragging, cached GPU overview previews, and undoable Engine Core commands.

use iced::Point;
use iced::widget::image::Handle;
use photon_image_viewer_engine::{
    CommandInvocation, EditAnchor9, EditCropRect, ExtraToolKind, GeminiCornerKind, GeminiDetectionReport,
    GeminiModeKind, GeminiSizeKind, GeminiWatermarkParams, GeminiWatermarkState, QuickEditPipeline, QuickEditState,
    QuickEditTab, ViewerState, apply_quick_edit_rgba, clamp_crop_rect, compute_gemini_roi,
    detect_gemini_watermark_report, remove_gemini_watermark_for_preview, remove_gemini_watermark_with_report,
};
use photon_image_viewer_ui_iced_kit::GeminiShaderParams;
use photon_image_viewer_ui_iced_kit::quick_edit_kit::{ColorPickerEvent, SizeFormEvent};
use photon_image_viewer_ui_kit::{
    CropDragHandle, SizeFormState, SizeLocks, apply_crop_drag, format_hex_rgb, hit_test_crop_handle, parse_hex_rgba,
};
use serde_json::json;

use crate::snapshot::{GeminiMsg, QuickEditMsg, UiSnapshot};

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreviewCacheKey {
    generation: u64,
    edit: QuickEditState,
    show_uncropped: bool,
    draft_color: [u8; 4],
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct GeminiCacheKey {
    generation: u64,
    params: GeminiWatermarkParams,
}

/// Ephemeral UI-side state for Quick Edit forms, interactive crop drag, and cached GPU preview textures.
pub struct QuickEditController {
    pub tab: QuickEditTab,
    pub compare_original: bool,
    pub crop_form: SizeFormState,
    pub resize_form: SizeFormState,
    pub pad_texts: [String; 4],
    pub pad_hex_text: String,
    pub pad_draft_color: [u8; 4],
    pub pending_save_copy: bool,
    pub pending_gemini_save_copy: bool,
    // Interactive canvas crop drag state
    pub crop_hover_handle: Option<CropDragHandle>,
    active_crop_handle: Option<CropDragHandle>,
    crop_drag_start: Point,
    crop_drag_initial: [u32; 4],
    // Interactive canvas Gemini ROI drag/resize state
    pub gemini_hover_handle: Option<CropDragHandle>,
    active_gemini_handle: Option<CropDragHandle>,
    gemini_drag_start: Point,
    gemini_drag_initial: [u32; 4],
    pub gemini_draft_rect: Option<EditCropRect>,
    // Gemini draft sliders for smooth 60fps interaction before commit on release
    pub gemini_draft_logo_value: u8,
    pub gemini_draft_alpha_scale: u16,
    pub gemini_draft_offset_x: i32,
    pub gemini_draft_offset_y: i32,
    pub gemini_draft_strength: u8,
    pub gemini_draft_size: u32,
    pub gemini_draft_mx: u32,
    pub gemini_draft_my: u32,
    last_image_gen: u64,
    last_edit_synced: QuickEditState,
    last_gemini_synced: GeminiWatermarkState,
    preview_key: Option<PreviewCacheKey>,
    preview_handle: Option<(u32, u32, Handle)>,
    gemini_key: Option<GeminiCacheKey>,
    gemini_detect_key: Option<(u64, GeminiCornerKind, GeminiSizeKind)>,
    gemini_preview_handle: Option<Handle>,
    gemini_report: Option<GeminiDetectionReport>,
}

impl Default for QuickEditController {
    fn default() -> Self {
        Self {
            tab: QuickEditTab::Transform,
            compare_original: false,
            crop_form: SizeFormState::new(1, 1, false),
            resize_form: SizeFormState::new(1, 1, true),
            pad_texts: ["0".to_string(), "0".to_string(), "0".to_string(), "0".to_string()],
            pad_hex_text: "#FFFFFF".to_string(),
            pad_draft_color: [255, 255, 255, 255],
            pending_save_copy: false,
            pending_gemini_save_copy: false,
            crop_hover_handle: None,
            active_crop_handle: None,
            crop_drag_start: Point::ORIGIN,
            crop_drag_initial: [0, 0, 1, 1],
            gemini_hover_handle: None,
            active_gemini_handle: None,
            gemini_drag_start: Point::ORIGIN,
            gemini_drag_initial: [0, 0, 48, 48],
            gemini_draft_rect: None,
            gemini_draft_logo_value: 255,
            gemini_draft_alpha_scale: 100,
            gemini_draft_offset_x: 0,
            gemini_draft_offset_y: 0,
            gemini_draft_strength: 100,
            gemini_draft_size: 48,
            gemini_draft_mx: 32,
            gemini_draft_my: 32,
            last_image_gen: 0,
            last_edit_synced: QuickEditState::default(),
            last_gemini_synced: GeminiWatermarkState::default(),
            preview_key: None,
            preview_handle: None,
            gemini_key: None,
            gemini_detect_key: None,
            gemini_preview_handle: None,
            gemini_report: None,
        }
    }
}

/// Action requested by [`QuickEditController`] for `GuiApp` to execute.
pub enum QuickEditAction {
    None,
    Dispatch(String, CommandInvocation),
    OpenSaveCopyDialog { suggested_path: String, format: String, for_gemini: bool },
}

impl QuickEditController {
    pub fn is_crop_dragging(&self) -> bool {
        self.active_crop_handle.is_some()
    }

    pub fn is_gemini_dragging(&self) -> bool {
        self.active_gemini_handle.is_some()
    }

    /// Synchronizes local form models and cached overview previews with the latest [`UiSnapshot`].
    pub fn sync_into_snapshot(&mut self, snap: &mut UiSnapshot) {
        if let Some(img) = &snap.viewer.image {
            let gen_changed = img.generation != self.last_image_gen;
            let edit_changed = snap.quick_edit != self.last_edit_synced;
            let gemini_changed = snap.gemini != self.last_gemini_synced;
            if gen_changed {
                self.last_image_gen = img.generation;
                self.compare_original = false;
                self.active_crop_handle = None;
                self.crop_hover_handle = None;
                self.active_gemini_handle = None;
                self.gemini_hover_handle = None;
                self.gemini_draft_rect = None;
                self.crop_form = SizeFormState::new(img.width, img.height, false);
                self.resize_form = SizeFormState::new(img.width, img.height, true);
            }
            if gen_changed || edit_changed {
                self.last_edit_synced = snap.quick_edit.clone();
                let (rw, rh) = snap.quick_edit.rotated_dimensions(img.width, img.height);
                let crop = snap.quick_edit.crop;
                let (cx, cy, cw, ch) = crop.map_or((0, 0, rw, rh), |c| (c.x, c.y, c.width, c.height));
                self.crop_form.sync_from_canonical(cx, cy, cw, ch, rw, rh);

                let (out_w, out_h) =
                    (snap.quick_edit.resize_width.unwrap_or(cw), snap.quick_edit.resize_height.unwrap_or(ch));
                self.resize_form.sync_from_canonical(0, 0, out_w, out_h, cw, ch);
                self.pad_texts = [
                    snap.quick_edit.pad_top.to_string(),
                    snap.quick_edit.pad_right.to_string(),
                    snap.quick_edit.pad_bottom.to_string(),
                    snap.quick_edit.pad_left.to_string(),
                ];
                self.pad_draft_color = snap.quick_edit.pad_fill_color;
                self.pad_hex_text = format_hex_rgb(self.pad_draft_color);
            }
            if gen_changed || gemini_changed {
                self.last_gemini_synced = snap.gemini.clone();
                self.gemini_draft_logo_value = snap.gemini.logo_value;
                self.gemini_draft_alpha_scale = snap.gemini.alpha_scale_pct;
                self.gemini_draft_offset_x = snap.gemini.offset_x;
                self.gemini_draft_offset_y = snap.gemini.offset_y;
                self.gemini_draft_strength = snap.gemini.strength;
                self.gemini_draft_size = snap.gemini.size_px;
                self.gemini_draft_mx = snap.gemini.margin_x;
                self.gemini_draft_my = snap.gemini.margin_y;
                self.gemini_draft_rect = snap.gemini.custom_rect;
            }
            self.refresh_preview_cache(&snap.viewer, &snap.quick_edit);
            self.refresh_gemini_preview_cache(&snap.viewer, &snap.gemini);
        } else {
            self.last_image_gen = 0;
            self.preview_key = None;
            self.preview_handle = None;
            self.gemini_key = None;
            self.gemini_detect_key = None;
            self.gemini_preview_handle = None;
            self.gemini_report = None;
            self.active_crop_handle = None;
            self.crop_hover_handle = None;
            self.active_gemini_handle = None;
            self.gemini_hover_handle = None;
            self.gemini_draft_rect = None;
        }

        match snap.viewer.extra_tool {
            ExtraToolKind::Transform => self.tab = QuickEditTab::Transform,
            ExtraToolKind::Crop => self.tab = QuickEditTab::Crop,
            ExtraToolKind::Resize => self.tab = QuickEditTab::Resize,
            _ => {}
        }
        snap.edit_tab = self.tab;
        if snap.viewer.extra_tools_open
            && (snap.viewer.extra_tool.is_quick_edit() || snap.viewer.extra_tool == ExtraToolKind::GeminiLogoRemover)
        {
            snap.compare_original = self.compare_original;
        }
        snap.crop_form = self.crop_form.clone();
        snap.resize_form = self.resize_form.clone();
        snap.pad_texts = self.pad_texts.clone();
        snap.pad_hex_text = self.pad_hex_text.clone();
        snap.pad_draft_color = self.pad_draft_color;
        snap.crop_hover_handle = self
            .active_crop_handle
            .or(self.active_gemini_handle)
            .or(self.crop_hover_handle)
            .or(self.gemini_hover_handle);
        snap.gemini_draft_logo_value = self.gemini_draft_logo_value;
        snap.gemini_draft_alpha_scale = self.gemini_draft_alpha_scale;
        snap.gemini_draft_offset_x = self.gemini_draft_offset_x;
        snap.gemini_draft_offset_y = self.gemini_draft_offset_y;
        snap.gemini_draft_strength = self.gemini_draft_strength;
        snap.gemini_draft_size = self.gemini_draft_size;
        snap.gemini_draft_mx = self.gemini_draft_mx;
        snap.gemini_draft_my = self.gemini_draft_my;
        snap.gemini_draft_rect = self.gemini_draft_rect;
        snap.gemini_report = self.gemini_report;
        snap.edit_preview_handle = if self.compare_original { None } else { self.preview_handle.clone() };
        snap.gemini_preview_handle = if self.compare_original { None } else { self.gemini_preview_handle.clone() };
        snap.gemini_shader_params = self.compute_gemini_shader_params(snap);
    }

    fn compute_gemini_shader_params(&self, snap: &UiSnapshot) -> Option<GeminiShaderParams> {
        if !snap.viewer.extra_tools_open
            || snap.viewer.extra_tool != ExtraToolKind::GeminiLogoRemover
            || !snap.gemini.enabled
            || snap.gemini.preview_baked
            || self.compare_original
            || !snap.gemini.gpu_preview
            || snap.gemini.mode != GeminiModeKind::Auto
        {
            return None;
        }
        let img = snap.viewer.image.as_ref()?;
        let should_apply = !snap.gemini.auto_region
            || self.active_gemini_handle.is_some()
            || snap.gemini.force
            || !snap.gemini.auto_detect
            || self.gemini_report.is_some_and(|r| r.detected || r.applied);
        if !should_apply || self.gemini_draft_strength == 0 {
            return None;
        }
        let roi = self.current_gemini_roi(snap, img.width, img.height);
        let fw = img.width.max(1) as f32;
        let fh = img.height.max(1) as f32;
        let base_alpha_scale = self.gemini_report.map_or_else(
            || snap.gemini.size_preset.to_codec().resolve(img.width, img.height).default_alpha_scale(),
            |r| r.estimated_alpha_scale.clamp(0.2, 2.0),
        );
        let base_alpha = 0.505 * base_alpha_scale;
        let user_scale = f32::from(self.gemini_draft_alpha_scale.clamp(25, 250)) / 100.0;
        let s = self.gemini_draft_strength.min(200);
        let blend = (f32::from(s) / 100.0).min(1.0);
        let boost = if s > 100 { f32::from(s) / 100.0 } else { 1.0 };
        let eff_alpha = (base_alpha * user_scale * boost).clamp(0.0, 0.94);
        Some(GeminiShaderParams {
            uv_rect: [roi.x as f32 / fw, roi.y as f32 / fh, roi.width as f32 / fw, roi.height as f32 / fh],
            px_size: [roi.width.max(1) as f32, roi.height.max(1) as f32],
            eff_alpha,
            logo_val: f32::from(self.gemini_draft_logo_value.clamp(128, 255)) / 255.0,
            blend,
            passes: snap.gemini.passes.clamp(1, 3),
        })
    }

    /// Computes `[crop_x, crop_y, crop_w, crop_h]` in canvas coordinates and active `zoom` for Crop mode.
    fn crop_screen_rect(&self, snap: &UiSnapshot, canvas_size: [f32; 2]) -> Option<([f32; 4], f32, u32, u32)> {
        if !snap.viewer.extra_tools_open || snap.viewer.extra_tool != ExtraToolKind::Crop || self.compare_original {
            return None;
        }
        let img = snap.viewer.image.as_ref()?;
        let (rw, rh) = snap.quick_edit.rotated_dimensions(img.width, img.height);
        let zoom = if snap.viewer.fit_mode {
            let avail_w = (canvas_size[0] - 24.0).max(16.0);
            let avail_h = (canvas_size[1] - 24.0).max(16.0);
            (avail_w / rw.max(1) as f32).min(avail_h / rh.max(1) as f32).clamp(0.05, 32.0)
        } else {
            snap.viewer.zoom
        };
        let draw_w = rw.max(1) as f32 * zoom;
        let draw_h = rh.max(1) as f32 * zoom;
        let img_x = (canvas_size[0] - draw_w) * 0.5 + snap.viewer.pan[0];
        let img_y = (canvas_size[1] - draw_h) * 0.5 + snap.viewer.pan[1];
        let rect = [
            img_x + self.crop_form.x as f32 * zoom,
            img_y + self.crop_form.y as f32 * zoom,
            (self.crop_form.width_px as f32 * zoom).max(2.0),
            (self.crop_form.height_px as f32 * zoom).max(2.0),
        ];
        Some((rect, zoom, rw, rh))
    }

    pub fn on_canvas_hover(&mut self, pos: Point, snap: &UiSnapshot, canvas_size: [f32; 2]) {
        if self.active_crop_handle.is_none() {
            self.crop_hover_handle = self
                .crop_screen_rect(snap, canvas_size)
                .and_then(|(rect, _, _, _)| hit_test_crop_handle([pos.x, pos.y], rect, 10.0));
        }
        if self.active_gemini_handle.is_none() {
            self.gemini_hover_handle = self
                .gemini_screen_rect(snap, canvas_size)
                .and_then(|(_, rect, _, _, _)| hit_test_crop_handle([pos.x, pos.y], rect, 10.0));
        }
    }

    fn current_gemini_roi(&self, snap: &UiSnapshot, img_w: u32, img_h: u32) -> EditCropRect {
        if let Some(r) = self.gemini_draft_rect {
            return r;
        }
        if snap.gemini.enabled
            && !snap.gemini.preview_baked
            && let Some(rep) = self.gemini_report
            && (rep.applied || rep.detected)
        {
            if snap.gemini.auto_region && (self.gemini_draft_offset_x != 0 || self.gemini_draft_offset_y != 0) {
                let max_x = img_w.saturating_sub(rep.rect.width) as i32;
                let max_y = img_h.saturating_sub(rep.rect.height) as i32;
                return clamp_crop_rect(
                    EditCropRect {
                        x: (rep.rect.x as i32 + self.gemini_draft_offset_x).clamp(0, max_x) as u32,
                        y: (rep.rect.y as i32 + self.gemini_draft_offset_y).clamp(0, max_y) as u32,
                        width: rep.rect.width,
                        height: rep.rect.height,
                    },
                    img_w,
                    img_h,
                );
            }
            return rep.rect;
        }
        let mut live_params = snap.gemini.to_params();
        live_params.offset_x = self.gemini_draft_offset_x;
        live_params.offset_y = self.gemini_draft_offset_y;
        live_params.size_px = self.gemini_draft_size;
        live_params.margin_x = self.gemini_draft_mx;
        live_params.margin_y = self.gemini_draft_my;
        compute_gemini_roi(img_w, img_h, &live_params)
    }

    fn gemini_screen_rect(
        &self,
        snap: &UiSnapshot,
        canvas_size: [f32; 2],
    ) -> Option<(EditCropRect, [f32; 4], f32, u32, u32)> {
        if !snap.viewer.extra_tools_open
            || snap.viewer.extra_tool != ExtraToolKind::GeminiLogoRemover
            || !snap.gemini.show_region
            || self.compare_original
        {
            return None;
        }
        let img = snap.viewer.image.as_ref()?;
        let zoom = snap.viewer.effective_zoom(canvas_size[0], canvas_size[1]);
        let draw_w = img.width as f32 * zoom;
        let draw_h = img.height as f32 * zoom;
        let img_x = (canvas_size[0] - draw_w) * 0.5 + snap.viewer.pan[0];
        let img_y = (canvas_size[1] - draw_h) * 0.5 + snap.viewer.pan[1];
        let roi = self.current_gemini_roi(snap, img.width, img.height);
        let rect = [
            img_x + roi.x as f32 * zoom,
            img_y + roi.y as f32 * zoom,
            (roi.width as f32 * zoom).max(4.0),
            (roi.height as f32 * zoom).max(4.0),
        ];
        Some((roi, rect, zoom, img.width, img.height))
    }

    pub fn try_begin_gemini_drag(&mut self, pos: Point, snap: &UiSnapshot, canvas_size: [f32; 2]) -> bool {
        let Some((roi, rect, _, _, _)) = self.gemini_screen_rect(snap, canvas_size) else {
            return false;
        };
        let Some(handle) = hit_test_crop_handle([pos.x, pos.y], rect, 10.0) else {
            return false;
        };
        self.active_gemini_handle = Some(handle);
        self.gemini_hover_handle = Some(handle);
        self.gemini_drag_start = pos;
        self.gemini_drag_initial = [roi.x, roi.y, roi.width, roi.height];
        self.gemini_draft_rect = Some(roi);
        true
    }

    pub fn update_gemini_drag(&mut self, pos: Point, snap: &UiSnapshot, canvas_size: [f32; 2]) -> bool {
        let Some(handle) = self.active_gemini_handle else {
            return false;
        };
        let Some((_, _, zoom, iw, ih)) = self.gemini_screen_rect(snap, canvas_size) else {
            return false;
        };
        let dx_img = (pos.x - self.gemini_drag_start.x) / zoom.max(0.01);
        let dy_img = (pos.y - self.gemini_drag_start.y) / zoom.max(0.01);
        let [nx, ny, nw, nh] =
            apply_crop_drag(self.gemini_drag_initial, handle, [dx_img, dy_img], [iw, ih], SizeLocks::none(), 1.0);
        self.gemini_draft_rect = Some(EditCropRect { x: nx, y: ny, width: nw, height: nh });
        true
    }

    pub fn finish_gemini_drag(&mut self) -> Option<CommandInvocation> {
        let _handle = self.active_gemini_handle.take()?;
        let r = self.gemini_draft_rect?;
        Some(CommandInvocation::new(
            "viewer.gemini.setParams",
            json!({
                "auto_region": false,
                "custom_rect": { "x": r.x, "y": r.y, "width": r.width, "height": r.height },
                "offset_x": 0,
                "offset_y": 0,
            }),
        ))
    }

    pub fn try_begin_crop_drag(&mut self, pos: Point, snap: &UiSnapshot, canvas_size: [f32; 2]) -> bool {
        let Some((rect, _, _, _)) = self.crop_screen_rect(snap, canvas_size) else {
            return false;
        };
        let Some(handle) = hit_test_crop_handle([pos.x, pos.y], rect, 10.0) else {
            return false;
        };
        self.active_crop_handle = Some(handle);
        self.crop_hover_handle = Some(handle);
        self.crop_drag_start = pos;
        self.crop_drag_initial =
            [self.crop_form.x, self.crop_form.y, self.crop_form.width_px, self.crop_form.height_px];
        true
    }

    pub fn update_crop_drag(&mut self, pos: Point, snap: &UiSnapshot, canvas_size: [f32; 2]) -> bool {
        let Some(handle) = self.active_crop_handle else {
            return false;
        };
        let Some((_, zoom, rw, rh)) = self.crop_screen_rect(snap, canvas_size) else {
            return false;
        };
        let dx_img = (pos.x - self.crop_drag_start.x) / zoom.max(0.01);
        let dy_img = (pos.y - self.crop_drag_start.y) / zoom.max(0.01);
        let [nx, ny, nw, nh] = apply_crop_drag(
            self.crop_drag_initial,
            handle,
            [dx_img, dy_img],
            [rw, rh],
            self.crop_form.locks,
            self.crop_form.ratio_value,
        );
        self.crop_form.sync_from_canonical(nx, ny, nw, nh, rw, rh);
        self.crop_form.preset_id = "custom".to_string();
        true
    }

    pub fn finish_crop_drag(&mut self) -> Option<CommandInvocation> {
        let _handle = self.active_crop_handle.take()?;
        Some(CommandInvocation::new(
            "viewer.edit.setCrop",
            json!({
                "x": self.crop_form.x,
                "y": self.crop_form.y,
                "width": self.crop_form.width_px,
                "height": self.crop_form.height_px,
            }),
        ))
    }

    fn refresh_preview_cache(&mut self, viewer: &ViewerState, edit: &QuickEditState) {
        let Some(img) = &viewer.image else {
            self.preview_key = None;
            self.preview_handle = None;
            return;
        };
        if !viewer.extra_tools_open || !viewer.extra_tool.is_quick_edit() {
            self.preview_key = None;
            self.preview_handle = None;
            return;
        }
        let show_uncropped = viewer.extra_tool == ExtraToolKind::Crop;
        let dirty = edit.is_dirty(img.width, img.height);
        if !dirty {
            self.preview_key = None;
            self.preview_handle = None;
            return;
        }
        let key = PreviewCacheKey {
            generation: img.generation,
            edit: edit.clone(),
            show_uncropped,
            draft_color: self.pad_draft_color,
        };
        if self.preview_key.as_ref() == Some(&key) {
            return;
        }

        let ov_w = img.overview_width.max(1);
        let ov_h = img.overview_height.max(1);
        let sx = f64::from(ov_w) / f64::from(img.width.max(1));
        let sy = f64::from(ov_h) / f64::from(img.height.max(1));

        let mut pipe: QuickEditPipeline = edit.to_pipeline();
        if !edit.pad_fill_transparent {
            pipe.pad_fill = photon_image_viewer_engine::PadFill::Solid(self.pad_draft_color);
        }
        if show_uncropped {
            pipe.crop = None;
            pipe.resize_width = None;
            pipe.resize_height = None;
            pipe.fit_mode = photon_image_viewer_engine::ResizeFitMode::Scale;
            pipe.pad_margins = photon_image_viewer_engine::PadMargins::default();
        } else {
            let (ov_rot_w, ov_rot_h) = photon_image_viewer_engine::rotated_dimensions(ov_w, ov_h, pipe.quarter_turns);
            let (full_rot_w, full_rot_h) = edit.rotated_dimensions(img.width, img.height);
            let rsx = f64::from(ov_rot_w) / f64::from(full_rot_w.max(1));
            let rsy = f64::from(ov_rot_h) / f64::from(full_rot_h.max(1));
            if let Some(c) = pipe.crop {
                pipe.crop = Some(EditCropRect {
                    x: (f64::from(c.x) * rsx).round() as u32,
                    y: (f64::from(c.y) * rsy).round() as u32,
                    width: ((f64::from(c.width) * rsx).round() as u32).max(1),
                    height: ((f64::from(c.height) * rsy).round() as u32).max(1),
                });
            }
            let preview_scale = sx.min(sy).min(1.0);
            if let Some(rw) = pipe.resize_width {
                pipe.resize_width = Some(((f64::from(rw) * preview_scale).round() as u32).clamp(1, 2048));
            }
            if let Some(rh) = pipe.resize_height {
                pipe.resize_height = Some(((f64::from(rh) * preview_scale).round() as u32).clamp(1, 2048));
            }
            pipe.pad_margins.top = ((f64::from(pipe.pad_margins.top) * preview_scale).round() as u32).min(512);
            pipe.pad_margins.right = ((f64::from(pipe.pad_margins.right) * preview_scale).round() as u32).min(512);
            pipe.pad_margins.bottom = ((f64::from(pipe.pad_margins.bottom) * preview_scale).round() as u32).min(512);
            pipe.pad_margins.left = ((f64::from(pipe.pad_margins.left) * preview_scale).round() as u32).min(512);
            pipe.filter = photon_image_viewer_engine::ResampleFilter::Triangle;
        }

        if let Ok((pw, ph, rgba)) = apply_quick_edit_rgba(ov_w, ov_h, img.rgba8.as_ref().clone(), &pipe) {
            let (out_w, out_h) = if show_uncropped {
                edit.rotated_dimensions(img.width, img.height)
            } else {
                edit.output_dimensions(img.width, img.height)
            };
            self.preview_handle = Some((out_w, out_h, Handle::from_rgba(pw, ph, rgba)));
            self.preview_key = Some(key);
        }
    }

    fn refresh_gemini_preview_cache(&mut self, viewer: &ViewerState, gm: &GeminiWatermarkState) {
        let Some(img) = &viewer.image else {
            self.gemini_key = None;
            self.gemini_detect_key = None;
            self.gemini_preview_handle = None;
            self.gemini_report = None;
            return;
        };
        if !viewer.extra_tools_open
            || viewer.extra_tool != ExtraToolKind::GeminiLogoRemover
            || !gm.enabled
            || gm.preview_baked
        {
            self.gemini_key = None;
            self.gemini_detect_key = None;
            self.gemini_preview_handle = None;
            self.gemini_report = None;
            return;
        }
        if self.active_gemini_handle.is_some() {
            return;
        }
        // In GPU preview + Auto Sparkle mode, the WGSL shader renders live at 60fps directly on full-res tiles.
        // We only run a fast corner-only detection once per (image, corner, preset) and never clone the full image.
        if gm.gpu_preview && gm.mode == GeminiModeKind::Auto {
            self.gemini_preview_handle = None;
            self.gemini_key = None;
            if !gm.auto_region {
                return;
            }
            let dkey = (img.generation, gm.corner, gm.size_preset);
            if self.gemini_detect_key == Some(dkey) {
                return;
            }
            let (fw, fh, rgba) = if let Some(lvl0) = img.pyramid.as_ref().and_then(|pyr| pyr.first()) {
                (lvl0.width, lvl0.height, lvl0.rgba8.as_ref().as_slice())
            } else {
                (img.overview_width.max(1), img.overview_height.max(1), img.rgba8.as_ref().as_slice())
            };
            if let Ok(report) = detect_gemini_watermark_report(fw, fh, rgba, &gm.to_params()) {
                self.gemini_report = Some(report);
                self.gemini_detect_key = Some(dkey);
            }
            return;
        }

        // In CPU preview / Inpaint mode, recompute only on committed state changes (not intermediate slider ticks)
        // so dragging sliders and resizing the box remain smooth at 60fps.
        let committed_params = gm.to_params();
        let key = GeminiCacheKey { generation: img.generation, params: committed_params };
        if self.gemini_key.as_ref() == Some(&key) {
            return;
        }

        let ov_w = img.overview_width.max(1);
        let ov_h = img.overview_height.max(1);
        let res = if let Some(lvl0) = img.pyramid.as_ref().and_then(|pyr| pyr.first()) {
            remove_gemini_watermark_for_preview(
                (lvl0.width, lvl0.height, lvl0.rgba8.as_ref()),
                (ov_w, ov_h, img.rgba8.as_ref().clone()),
                &committed_params,
            )
        } else {
            remove_gemini_watermark_with_report(ov_w, ov_h, img.rgba8.as_ref().clone(), &committed_params)
        };

        if let Ok((cleaned, report)) = res {
            self.gemini_preview_handle = Some(Handle::from_rgba(ov_w, ov_h, cleaned));
            self.gemini_report = Some(report);
            self.gemini_key = Some(key);
        }
    }

    /// Processes a [`QuickEditMsg`] and returns an optional engine command or dialog request.
    pub fn handle_message(&mut self, msg: QuickEditMsg, snap: &UiSnapshot) -> QuickEditAction {
        let Some(img) = &snap.viewer.image else {
            return QuickEditAction::None;
        };
        let (rw, rh) = snap.quick_edit.rotated_dimensions(img.width, img.height);
        let (cw, ch) = snap.quick_edit.cropped_dimensions(img.width, img.height);

        match msg {
            QuickEditMsg::SelectTab(tab) => {
                self.tab = tab;
                self.active_crop_handle = None;
                self.crop_hover_handle = None;
                QuickEditAction::None
            }
            QuickEditMsg::Undo => QuickEditAction::Dispatch(
                "edit.undo".to_string(),
                CommandInvocation::new("engine.history.undo", json!({})),
            ),
            QuickEditMsg::Redo => QuickEditAction::Dispatch(
                "edit.redo".to_string(),
                CommandInvocation::new("engine.history.redo", json!({})),
            ),
            QuickEditMsg::ToggleCompare => {
                self.compare_original = !self.compare_original;
                QuickEditAction::None
            }
            QuickEditMsg::ResetAll => QuickEditAction::Dispatch(
                "edit.reset_all".to_string(),
                CommandInvocation::new("viewer.edit.resetAll", json!({})),
            ),
            QuickEditMsg::ResetSection(section) => QuickEditAction::Dispatch(
                format!("edit.reset.{section}"),
                CommandInvocation::new("viewer.edit.resetSection", json!({ "section": section })),
            ),
            QuickEditMsg::Rotate(delta) => QuickEditAction::Dispatch(
                "edit.rotate".to_string(),
                CommandInvocation::new("viewer.edit.rotate", json!({ "delta_quarters": delta })),
            ),
            QuickEditMsg::Flip(axis) => QuickEditAction::Dispatch(
                format!("edit.flip.{axis}"),
                CommandInvocation::new("viewer.edit.flip", json!({ "axis": axis })),
            ),
            QuickEditMsg::CropForm(ev) => self.handle_crop_form_event(ev, rw, rh),
            QuickEditMsg::ResizeForm(ev) => self.handle_resize_form_event(ev, cw, ch),
            QuickEditMsg::SetFitMode(mode) => QuickEditAction::Dispatch(
                "edit.fit_mode".to_string(),
                CommandInvocation::new("viewer.edit.setResize", json!({ "fit_mode": mode.as_str() })),
            ),
            QuickEditMsg::SetFilter(filter) => QuickEditAction::Dispatch(
                "edit.filter".to_string(),
                CommandInvocation::new("viewer.edit.setResize", json!({ "filter": filter.as_str() })),
            ),
            QuickEditMsg::SetPadUniform(uniform) => {
                let top = self.pad_texts[0].trim().parse::<u32>().unwrap_or(snap.quick_edit.pad_top);
                QuickEditAction::Dispatch(
                    "edit.pad.uniform".to_string(),
                    CommandInvocation::new("viewer.edit.setPadding", json!({ "uniform": uniform, "top": top })),
                )
            }
            QuickEditMsg::PadTextChanged(idx, val) => {
                if idx < 4 {
                    self.pad_texts[idx] = val;
                }
                QuickEditAction::None
            }
            QuickEditMsg::PadTextSubmit(idx) => {
                let parsed = self.pad_texts.get(idx).and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0);
                let params = match idx {
                    0 => json!({ "top": parsed }),
                    1 => json!({ "right": parsed }),
                    2 => json!({ "bottom": parsed }),
                    _ => json!({ "left": parsed }),
                };
                QuickEditAction::Dispatch(
                    "edit.pad.margin".to_string(),
                    CommandInvocation::new("viewer.edit.setPadding", params),
                )
            }
            QuickEditMsg::SetAnchor(anchor) => QuickEditAction::Dispatch(
                "edit.pad.anchor".to_string(),
                CommandInvocation::new("viewer.edit.setPadding", json!({ "anchor": anchor.as_str() })),
            ),
            QuickEditMsg::SetPadTransparent(transparent) => QuickEditAction::Dispatch(
                "edit.pad.transparent".to_string(),
                CommandInvocation::new("viewer.edit.setPadding", json!({ "transparent": transparent })),
            ),
            QuickEditMsg::ColorPicker(ev) => self.handle_color_picker_event(ev),
            QuickEditMsg::SaveCopy => suggested_save_dialog(&img.path, "edited", false),
            QuickEditMsg::SaveOverwrite => QuickEditAction::Dispatch(
                "edit.save".to_string(),
                CommandInvocation::new("viewer.edit.save", json!({})),
            ),
        }
    }

    fn handle_color_picker_event(&mut self, ev: ColorPickerEvent) -> QuickEditAction {
        match ev {
            ColorPickerEvent::HexChanged(raw) => {
                self.pad_hex_text = raw;
                QuickEditAction::None
            }
            ColorPickerEvent::HexSubmit => {
                if let Some(rgba) = parse_hex_rgba(&self.pad_hex_text) {
                    self.pad_draft_color = rgba;
                    self.pad_hex_text = format_hex_rgb(rgba);
                    QuickEditAction::Dispatch(
                        "edit.pad.color".to_string(),
                        CommandInvocation::new(
                            "viewer.edit.setPadding",
                            json!({ "transparent": false, "color": rgba }),
                        ),
                    )
                } else {
                    self.pad_hex_text = format_hex_rgb(self.pad_draft_color);
                    QuickEditAction::None
                }
            }
            ColorPickerEvent::ChannelChanged(idx, val) => {
                if idx < 3 {
                    self.pad_draft_color[idx] = val;
                    self.pad_draft_color[3] = 255;
                    self.pad_hex_text = format_hex_rgb(self.pad_draft_color);
                }
                QuickEditAction::None
            }
            ColorPickerEvent::ChannelRelease => QuickEditAction::Dispatch(
                "edit.pad.color".to_string(),
                CommandInvocation::new(
                    "viewer.edit.setPadding",
                    json!({ "transparent": false, "color": self.pad_draft_color }),
                ),
            ),
            ColorPickerEvent::PickSwatch(rgba) => {
                self.pad_draft_color = rgba;
                self.pad_hex_text = format_hex_rgb(rgba);
                QuickEditAction::Dispatch(
                    "edit.pad.color".to_string(),
                    CommandInvocation::new("viewer.edit.setPadding", json!({ "transparent": false, "color": rgba })),
                )
            }
        }
    }

    /// Processes a [`GeminiMsg`] for the Gemini Logo Remover tab.
    pub fn handle_gemini_message(&mut self, msg: GeminiMsg, snap: &UiSnapshot) -> QuickEditAction {
        let Some(img) = &snap.viewer.image else {
            return QuickEditAction::None;
        };
        match msg {
            GeminiMsg::Undo => QuickEditAction::Dispatch(
                "gemini.undo".to_string(),
                CommandInvocation::new("engine.history.undo", json!({})),
            ),
            GeminiMsg::Redo => QuickEditAction::Dispatch(
                "gemini.redo".to_string(),
                CommandInvocation::new("engine.history.redo", json!({})),
            ),
            GeminiMsg::ToggleCompare => {
                self.compare_original = !self.compare_original;
                QuickEditAction::None
            }
            GeminiMsg::Reset => QuickEditAction::Dispatch(
                "gemini.reset".to_string(),
                CommandInvocation::new("viewer.gemini.reset", json!({})),
            ),
            GeminiMsg::SetEnabled(enabled) => QuickEditAction::Dispatch(
                "gemini.enable".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "enabled": enabled })),
            ),
            GeminiMsg::SetMode(mode) => QuickEditAction::Dispatch(
                "gemini.mode".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "mode": mode.as_str() })),
            ),
            GeminiMsg::SetSizePreset(preset) => QuickEditAction::Dispatch(
                "gemini.size_preset".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "size_preset": preset.as_str() })),
            ),
            GeminiMsg::SetAutoDetect(auto_detect) => QuickEditAction::Dispatch(
                "gemini.auto_detect".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "auto_detect": auto_detect })),
            ),
            GeminiMsg::SetForce(force) => QuickEditAction::Dispatch(
                "gemini.force".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "force": force })),
            ),
            GeminiMsg::LogoValueChanged(v) => {
                self.gemini_draft_logo_value = v;
                QuickEditAction::None
            }
            GeminiMsg::LogoValueRelease => QuickEditAction::Dispatch(
                "gemini.logo_value".to_string(),
                CommandInvocation::new(
                    "viewer.gemini.setParams",
                    json!({ "logo_value": self.gemini_draft_logo_value }),
                ),
            ),
            GeminiMsg::AlphaScaleChanged(v) => {
                self.gemini_draft_alpha_scale = v;
                QuickEditAction::None
            }
            GeminiMsg::AlphaScaleRelease => QuickEditAction::Dispatch(
                "gemini.alpha_scale".to_string(),
                CommandInvocation::new(
                    "viewer.gemini.setParams",
                    json!({ "alpha_scale_pct": self.gemini_draft_alpha_scale }),
                ),
            ),
            GeminiMsg::OffsetXChanged(v) => {
                self.gemini_draft_offset_x = v;
                QuickEditAction::None
            }
            GeminiMsg::OffsetXRelease => QuickEditAction::Dispatch(
                "gemini.offset_x".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "offset_x": self.gemini_draft_offset_x })),
            ),
            GeminiMsg::OffsetYChanged(v) => {
                self.gemini_draft_offset_y = v;
                QuickEditAction::None
            }
            GeminiMsg::OffsetYRelease => QuickEditAction::Dispatch(
                "gemini.offset_y".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "offset_y": self.gemini_draft_offset_y })),
            ),
            GeminiMsg::SetPasses(passes) => QuickEditAction::Dispatch(
                "gemini.passes".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "passes": passes })),
            ),
            GeminiMsg::SetAutoRegion(auto_region) => {
                if auto_region {
                    self.gemini_draft_rect = None;
                    QuickEditAction::Dispatch(
                        "gemini.auto_region".to_string(),
                        CommandInvocation::new("viewer.gemini.setParams", json!({ "auto_region": true })),
                    )
                } else {
                    let roi = self.current_gemini_roi(snap, img.width, img.height);
                    self.gemini_draft_rect = Some(roi);
                    QuickEditAction::Dispatch(
                        "gemini.auto_region".to_string(),
                        CommandInvocation::new(
                            "viewer.gemini.setParams",
                            json!({
                                "auto_region": false,
                                "show_region": true,
                                "custom_rect": { "x": roi.x, "y": roi.y, "width": roi.width, "height": roi.height },
                                "offset_x": 0,
                                "offset_y": 0,
                            }),
                        ),
                    )
                }
            }
            GeminiMsg::SetCorner(corner) => QuickEditAction::Dispatch(
                "gemini.corner".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "corner": corner.as_str() })),
            ),
            GeminiMsg::SetShowRegion(show) => QuickEditAction::Dispatch(
                "gemini.show_region".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "show_region": show })),
            ),
            GeminiMsg::SetGpuPreview(gpu_preview) => QuickEditAction::Dispatch(
                "gemini.gpu_preview".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "gpu_preview": gpu_preview })),
            ),
            GeminiMsg::StrengthChanged(v) => {
                self.gemini_draft_strength = v;
                QuickEditAction::None
            }
            GeminiMsg::StrengthRelease => QuickEditAction::Dispatch(
                "gemini.strength".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "strength": self.gemini_draft_strength })),
            ),
            GeminiMsg::SizeChanged(v) => {
                self.gemini_draft_size = v;
                QuickEditAction::None
            }
            GeminiMsg::SizeRelease => QuickEditAction::Dispatch(
                "gemini.size".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "size_px": self.gemini_draft_size })),
            ),
            GeminiMsg::MarginXChanged(v) => {
                self.gemini_draft_mx = v;
                QuickEditAction::None
            }
            GeminiMsg::MarginXRelease => QuickEditAction::Dispatch(
                "gemini.mx".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "margin_x": self.gemini_draft_mx })),
            ),
            GeminiMsg::MarginYChanged(v) => {
                self.gemini_draft_my = v;
                QuickEditAction::None
            }
            GeminiMsg::MarginYRelease => QuickEditAction::Dispatch(
                "gemini.my".to_string(),
                CommandInvocation::new("viewer.gemini.setParams", json!({ "margin_y": self.gemini_draft_my })),
            ),
            GeminiMsg::RectXChanged(x) => {
                let mut r = self.current_gemini_roi(snap, img.width, img.height);
                r.x = x.min(img.width.saturating_sub(r.width));
                self.gemini_draft_rect = Some(r);
                QuickEditAction::None
            }
            GeminiMsg::RectYChanged(y) => {
                let mut r = self.current_gemini_roi(snap, img.width, img.height);
                r.y = y.min(img.height.saturating_sub(r.height));
                self.gemini_draft_rect = Some(r);
                QuickEditAction::None
            }
            GeminiMsg::RectWidthChanged(w) => {
                let mut r = self.current_gemini_roi(snap, img.width, img.height);
                r.width = w.clamp(8, img.width.max(8));
                r.x = r.x.min(img.width.saturating_sub(r.width));
                self.gemini_draft_rect = Some(r);
                QuickEditAction::None
            }
            GeminiMsg::RectHeightChanged(h) => {
                let mut r = self.current_gemini_roi(snap, img.width, img.height);
                r.height = h.clamp(8, img.height.max(8));
                r.y = r.y.min(img.height.saturating_sub(r.height));
                self.gemini_draft_rect = Some(r);
                QuickEditAction::None
            }
            GeminiMsg::RectRelease => {
                let r = self.current_gemini_roi(snap, img.width, img.height);
                QuickEditAction::Dispatch(
                    "gemini.rect".to_string(),
                    CommandInvocation::new(
                        "viewer.gemini.setParams",
                        json!({
                            "auto_region": false,
                            "custom_rect": { "x": r.x, "y": r.y, "width": r.width, "height": r.height },
                            "offset_x": 0,
                            "offset_y": 0,
                        }),
                    ),
                )
            }
            GeminiMsg::SaveCopy => suggested_save_dialog(&img.path, "clean", true),
            GeminiMsg::SaveOverwrite => QuickEditAction::Dispatch(
                "gemini.save".to_string(),
                CommandInvocation::new("viewer.gemini.save", json!({})),
            ),
        }
    }

    fn handle_crop_form_event(&mut self, ev: SizeFormEvent, rw: u32, rh: u32) -> QuickEditAction {
        let mut commit = false;
        match ev {
            SizeFormEvent::XChanged(v) => self.crop_form.x_text = v,
            SizeFormEvent::YChanged(v) => self.crop_form.y_text = v,
            SizeFormEvent::XYSubmit => commit = self.crop_form.commit_xy(rw, rh),
            SizeFormEvent::WidthChanged(v) => self.crop_form.width_text = v,
            SizeFormEvent::WidthSubmit => commit = self.crop_form.commit_width(rw, rh, true),
            SizeFormEvent::HeightChanged(v) => self.crop_form.height_text = v,
            SizeFormEvent::HeightSubmit => commit = self.crop_form.commit_height(rw, rh, true),
            SizeFormEvent::RatioChanged(v) => self.crop_form.ratio_text = v,
            SizeFormEvent::RatioSubmit => commit = self.crop_form.commit_ratio(rw, rh, true),
            SizeFormEvent::ToggleWidthUnit => self.crop_form.toggle_width_unit(rw),
            SizeFormEvent::ToggleHeightUnit => self.crop_form.toggle_height_unit(rh),
            SizeFormEvent::ToggleLock(field) => self.crop_form.locks.toggle(field),
            SizeFormEvent::SwapDimensions => {
                self.crop_form.swap_dimensions(rw, rh, true);
                commit = true;
            }
            SizeFormEvent::SelectPreset(id) => {
                self.crop_form.apply_crop_preset(&id, rw, rh);
                commit = true;
            }
        }
        if commit {
            QuickEditAction::Dispatch(
                "edit.crop".to_string(),
                CommandInvocation::new(
                    "viewer.edit.setCrop",
                    json!({
                        "x": self.crop_form.x,
                        "y": self.crop_form.y,
                        "width": self.crop_form.width_px,
                        "height": self.crop_form.height_px,
                    }),
                ),
            )
        } else {
            QuickEditAction::None
        }
    }

    fn handle_resize_form_event(&mut self, ev: SizeFormEvent, cw: u32, ch: u32) -> QuickEditAction {
        let mut commit = false;
        match ev {
            SizeFormEvent::XChanged(_) | SizeFormEvent::YChanged(_) | SizeFormEvent::XYSubmit => {}
            SizeFormEvent::WidthChanged(v) => self.resize_form.width_text = v,
            SizeFormEvent::WidthSubmit => commit = self.resize_form.commit_width(cw, ch, false),
            SizeFormEvent::HeightChanged(v) => self.resize_form.height_text = v,
            SizeFormEvent::HeightSubmit => commit = self.resize_form.commit_height(cw, ch, false),
            SizeFormEvent::RatioChanged(v) => self.resize_form.ratio_text = v,
            SizeFormEvent::RatioSubmit => commit = self.resize_form.commit_ratio(cw, ch, false),
            SizeFormEvent::ToggleWidthUnit => self.resize_form.toggle_width_unit(cw),
            SizeFormEvent::ToggleHeightUnit => self.resize_form.toggle_height_unit(ch),
            SizeFormEvent::ToggleLock(field) => self.resize_form.locks.toggle(field),
            SizeFormEvent::SwapDimensions => {
                self.resize_form.swap_dimensions(cw, ch, false);
                commit = true;
            }
            SizeFormEvent::SelectPreset(id) => {
                self.resize_form.apply_resize_preset(&id, cw, ch);
                commit = true;
            }
        }
        if commit {
            QuickEditAction::Dispatch(
                "edit.resize".to_string(),
                CommandInvocation::new(
                    "viewer.edit.setResize",
                    json!({
                        "width": self.resize_form.width_px,
                        "height": self.resize_form.height_px,
                    }),
                ),
            )
        } else {
            QuickEditAction::None
        }
    }

    pub fn anchor_index(anchor: EditAnchor9) -> usize {
        EditAnchor9::ALL.iter().position(|&a| a == anchor).unwrap_or(4)
    }
}

fn suggested_save_dialog(path: &std::path::Path, suffix: &str, for_gemini: bool) -> QuickEditAction {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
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
    QuickEditAction::OpenSaveCopyDialog { suggested_path: suggested, format: fmt.to_string(), for_gemini }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use photon_image_viewer_engine::{CropSpec, LoadedImage};

    use super::*;

    fn loaded_image(width: u32, height: u32, generation: u64) -> LoadedImage {
        LoadedImage {
            path: PathBuf::from("sample.png"),
            name: "sample.png".to_string(),
            mime_type: "image/png".to_string(),
            width,
            height,
            overview_width: width,
            overview_height: height,
            rgba8: Arc::new(vec![128; (width * height * 4) as usize]),
            pyramid: None,
            generation,
        }
    }

    #[test]
    fn crop_reload_resets_crop_frame_to_full_new_image() {
        let mut ctrl = QuickEditController { tab: QuickEditTab::Crop, ..Default::default() };
        let mut snap = UiSnapshot::default();
        snap.viewer.extra_tools_open = true;
        snap.viewer.extra_tool = ExtraToolKind::Crop;
        snap.viewer.image = Some(loaded_image(200, 100, 1));
        snap.quick_edit.crop = Some(CropSpec { x: 20, y: 10, width: 80, height: 50 });

        ctrl.sync_into_snapshot(&mut snap);
        assert_eq!(
            (snap.crop_form.x, snap.crop_form.y, snap.crop_form.width_px, snap.crop_form.height_px),
            (20, 10, 80, 50)
        );

        // Simulate reload after saving the cropped 80x50 image
        snap.viewer.image = Some(loaded_image(80, 50, 2));
        snap.quick_edit = QuickEditState::default();
        ctrl.sync_into_snapshot(&mut snap);

        assert_eq!(snap.edit_tab, QuickEditTab::Crop);
        assert_eq!(
            (snap.crop_form.x, snap.crop_form.y, snap.crop_form.width_px, snap.crop_form.height_px),
            (0, 0, 80, 50)
        );
        assert_eq!((snap.resize_form.width_px, snap.resize_form.height_px), (80, 50));
        assert!(!snap.compare_original);
    }
}
