use std::path::PathBuf;
use std::sync::Arc;

pub use photon_image_viewer_codecs::MipLevel;
use serde::{Deserialize, Serialize};

/// Non-blocking image decode lifecycle tracked in [`ViewerState`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    Error,
}

/// Decoded RGBA8 image held via `Arc` so UI snapshots clone in O(1).
///
/// For images exceeding [`crate::decode::DecodeBudget`] (`> 4096 px` or `> 64 MiB`),
/// `rgba8` holds the fast base overview (`<= 2048 px` with `overview_width x overview_height`),
/// while `pyramid` carries full-res to overview LOD buffers for seam-free `512x512` tiled rendering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedImage {
    pub path: PathBuf,
    pub name: String,
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
    pub overview_width: u32,
    pub overview_height: u32,
    pub rgba8: Arc<Vec<u8>>,
    pub pyramid: Option<Arc<Vec<MipLevel>>>,
    pub generation: u64,
}

/// Active tool selected in the right-hand Extra Tools sidebar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtraToolKind {
    #[default]
    Transform,
    Crop,
    Resize,
    Denoise,
    ColorAdjustments,
    AiBackgroundRemover,
    AiWatermarkRemover,
    GeminiLogoRemover,
}

impl ExtraToolKind {
    pub const ALL: &'static [Self] = &[
        Self::Transform,
        Self::Crop,
        Self::Resize,
        Self::Denoise,
        Self::ColorAdjustments,
        Self::AiBackgroundRemover,
        Self::AiWatermarkRemover,
        Self::GeminiLogoRemover,
    ];

    pub const fn is_quick_edit(self) -> bool {
        matches!(self, Self::Transform | Self::Crop | Self::Resize)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Transform => "transform",
            Self::Crop => "crop",
            Self::Resize => "resize",
            Self::Denoise => "denoise",
            Self::ColorAdjustments => "color_adjustments",
            Self::AiBackgroundRemover => "ai_bg_remover",
            Self::AiWatermarkRemover => "ai_watermark_remover",
            Self::GeminiLogoRemover => "gemini_logo_remover",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Transform => "viewer.edit.tab.transform",
            Self::Crop => "viewer.edit.tab.crop",
            Self::Resize => "viewer.edit.tab.resize",
            Self::Denoise => "viewer.extra_tools.denoise",
            Self::ColorAdjustments => "viewer.extra_tools.color_adjustments",
            Self::AiBackgroundRemover => "viewer.extra_tools.ai_bg_remover",
            Self::AiWatermarkRemover => "viewer.extra_tools.ai_watermark_remover",
            Self::GeminiLogoRemover => "viewer.extra_tools.gemini_logo_remover",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "transform" | "quick_edit" => Some(Self::Transform),
            "crop" => Some(Self::Crop),
            "resize" => Some(Self::Resize),
            "denoise" | "image_denoise" => Some(Self::Denoise),
            "color_adjustments" | "color_adjust" => Some(Self::ColorAdjustments),
            "ai_bg_remover" | "ai_background_remover" => Some(Self::AiBackgroundRemover),
            "ai_watermark_remover" => Some(Self::AiWatermarkRemover),
            "gemini_logo_remover" => Some(Self::GeminiLogoRemover),
            _ => None,
        }
    }
}

/// Entry in the folder playlist / film strip.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistEntry {
    pub path: PathBuf,
    pub name: String,
    pub mime_type: String,
}

/// Viewer state slot owned by Engine Core.
#[derive(Clone, Debug)]
pub struct ViewerState {
    pub image: Option<LoadedImage>,
    pub load_status: LoadStatus,
    pub loading_path: Option<PathBuf>,
    pub load_error: Option<String>,
    pub load_seq: u64,
    pub playlist: Vec<PlaylistEntry>,
    pub playlist_epoch: u64,
    pub current_index: Option<usize>,
    pub zoom: f32,
    pub fit_mode: bool,
    pub pan: [f32; 2],
    pub rotation_deg: f32,
    pub playing: bool,
    pub filmstrip: bool,
    pub fullscreen: bool,
    pub view_mode: crate::view_mode::ViewMode,
    pub manga_rtl: bool,
    pub manga_cover_separate: bool,
    pub manga_page_gap: u16,
    pub manhwa_fit_mode: crate::view_mode::ManhwaFitMode,
    pub extra_tools_open: bool,
    pub extra_tool: ExtraToolKind,
    pub just_saved_tool: Option<ExtraToolKind>,
    pub open_request_seq: u64,
    pub open_with_request_seq: u64,
    pub last_canvas_size: [f32; 2],
    next_generation: u64,
}

impl Default for ViewerState {
    fn default() -> Self {
        Self {
            image: None,
            load_status: LoadStatus::Idle,
            loading_path: None,
            load_error: None,
            load_seq: 0,
            playlist: Vec::new(),
            playlist_epoch: 1,
            current_index: None,
            zoom: 1.0,
            fit_mode: true,
            pan: [0.0, 0.0],
            rotation_deg: 0.0,
            playing: false,
            filmstrip: false,
            fullscreen: false,
            view_mode: crate::view_mode::ViewMode::Single,
            manga_rtl: false,
            manga_cover_separate: true,
            manga_page_gap: 8,
            manhwa_fit_mode: crate::view_mode::ManhwaFitMode::Auto,
            extra_tools_open: false,
            extra_tool: ExtraToolKind::Transform,
            just_saved_tool: None,
            open_request_seq: 0,
            open_with_request_seq: 0,
            last_canvas_size: [1080.0, 620.0],
            next_generation: 1,
        }
    }
}

impl ViewerState {
    /// Computes display zoom given an available canvas `(w, h)`, respecting `fit_mode` and rotation.
    pub fn effective_zoom(&self, canvas_w: f32, canvas_h: f32) -> f32 {
        let Some(img) = &self.image else {
            return self.zoom;
        };
        if !self.fit_mode || canvas_w <= 1.0 || canvas_h <= 1.0 {
            return self.zoom;
        }
        let rad = self.rotation_deg.to_radians();
        let (sin, cos) = (rad.sin().abs(), rad.cos().abs());
        let iw = img.width as f32;
        let ih = img.height as f32;
        let bound_w = (iw * cos + ih * sin).max(1.0);
        let bound_h = (iw * sin + ih * cos).max(1.0);
        ((canvas_w - 24.0).max(16.0) / bound_w).min((canvas_h - 24.0).max(16.0) / bound_h).clamp(0.05, 32.0)
    }

    /// Computes rotated image visual dimensions `[w, h]` at `zoom`.
    pub fn rotated_visual_size(&self, zoom: f32) -> [f32; 2] {
        let Some(img) = &self.image else {
            return [0.0, 0.0];
        };
        let iw = img.width as f32 * zoom;
        let ih = img.height as f32 * zoom;
        let rad = self.rotation_deg.to_radians();
        let (sin, cos) = (rad.sin().abs(), rad.cos().abs());
        [iw * cos + ih * sin, iw * sin + ih * cos]
    }

    /// Clamps pan so image stays bounded cleanly inside or aligned to canvas `(canvas_w, canvas_h)`.
    pub fn clamp_pan(&mut self, canvas_w: f32, canvas_h: f32) {
        if self.image.is_none() || canvas_w <= 1.0 || canvas_h <= 1.0 {
            self.pan = [0.0, 0.0];
            return;
        }
        let zoom = self.effective_zoom(canvas_w, canvas_h);
        let [vis_w, vis_h] = self.rotated_visual_size(zoom);
        let max_x = ((vis_w - canvas_w).abs() * 0.5).max(0.0);
        let max_y = ((vis_h - canvas_h).abs() * 0.5).max(0.0);
        self.pan[0] = self.pan[0].clamp(-max_x, max_x);
        self.pan[1] = self.pan[1].clamp(-max_y, max_y);
    }

    /// Computes rendered image axis-aligned bounds `[min_x, min_y, max_x, max_y]` inside a canvas
    /// positioned at `(canvas_x, canvas_y)` with size `(canvas_w, canvas_h)`.
    pub fn rendered_image_bounds(&self, canvas_rect: [f32; 4]) -> Option<[f32; 4]> {
        let _img = self.image.as_ref()?;
        let cw = (canvas_rect[2] - canvas_rect[0]).max(1.0);
        let ch = (canvas_rect[3] - canvas_rect[1]).max(1.0);
        let zoom = self.effective_zoom(cw, ch);
        let [vis_w, vis_h] = self.rotated_visual_size(zoom);
        let cx = (canvas_rect[0] + canvas_rect[2]) * 0.5 + self.pan[0];
        let cy = (canvas_rect[1] + canvas_rect[3]) * 0.5 + self.pan[1];
        Some([cx - vis_w * 0.5, cy - vis_h * 0.5, cx + vis_w * 0.5, cy + vis_h * 0.5])
    }

    /// Formats synchronized left/right status bar summary strings (`[idx/total] file ...`, `mode`).
    pub fn status_bar_summary(&self, idle_text: &str) -> (String, String) {
        let Some(img) = &self.image else {
            return (idle_text.to_string(), "IDLE".to_string());
        };
        let total = self.playlist.len().max(1);
        let idx = self.current_index.map_or(1, |i| i + 1).min(total);
        let left = format!("[{idx}/{total}] {}  —  {}×{} ({})", img.name, img.width, img.height, img.mime_type);
        let mode = if self.fit_mode { "FIT" } else { "MANUAL" };
        let right = format!("{:.0}% · {:.0}° · {mode}", self.zoom * 100.0, self.rotation_deg);
        (left, right)
    }

    pub(crate) fn next_gen(&mut self) -> u64 {
        let g = self.next_generation;
        self.next_generation = self.next_generation.saturating_add(1);
        g
    }

    pub(crate) fn next_load_seq(&mut self) -> u64 {
        self.load_seq = self.load_seq.saturating_add(1);
        self.load_seq
    }
}

/// Optional async decode hook registered by GUI shells for non-blocking image loading.
#[derive(Clone, Default)]
pub struct AsyncDecodeHook {
    pub dispatcher: Option<Arc<dyn Fn(u64, PathBuf) + Send + Sync>>,
    pub scan_dispatcher: Option<Arc<dyn Fn(u64, PathBuf) + Send + Sync>>,
}
