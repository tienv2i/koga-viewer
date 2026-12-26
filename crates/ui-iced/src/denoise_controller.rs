//! Local controller (`L6`) for the Denoise Extra Tool: manages smooth slider drafts and
//! non-blocking latest-wins background previews.

use std::path::Path;
use std::sync::Arc;

use iced::widget::image::Handle;
use photon_image_viewer_engine::{
    CommandInvocation, DenoiseMethodKind, DenoiseParams, DenoiseState, ExtraToolKind, ViewerState, denoise_rgba,
};
use serde_json::json;

use crate::preview_worker::LatestWinsWorker;
use crate::snapshot::{DenoiseMsg, UiSnapshot};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DenoiseCacheKey {
    generation: u64,
    params: DenoiseParams,
}

struct DenoiseJob {
    key: DenoiseCacheKey,
    width: u32,
    height: u32,
    rgba: Arc<Vec<u8>>,
}

struct DenoiseResult {
    key: DenoiseCacheKey,
    width: u32,
    height: u32,
    rgba: Option<Vec<u8>>,
}

pub enum DenoiseAction {
    None,
    Dispatch(String, CommandInvocation),
    OpenSaveCopyDialog { suggested_path: String, format: String },
}

pub struct DenoiseController {
    pub compare_original: bool,
    pub pending_save_copy: bool,
    pub draft_luma: u8,
    pub draft_chroma: u8,
    pub draft_detail: u8,
    pub draft_strength: u8,
    last_image_gen: u64,
    last_synced: DenoiseState,
    submitted_key: Option<DenoiseCacheKey>,
    preview: Option<Handle>,
    worker: LatestWinsWorker<DenoiseJob, DenoiseResult>,
}

impl DenoiseController {
    pub fn new(wake_fn: Arc<dyn Fn() + Send + Sync>) -> Self {
        let d = DenoiseState::default();
        let worker = LatestWinsWorker::new(wake_fn, |job: DenoiseJob| {
            let rgba = denoise_rgba(job.width, job.height, job.rgba.as_ref().clone(), &job.key.params).ok();
            DenoiseResult { key: job.key, width: job.width, height: job.height, rgba }
        });
        Self {
            compare_original: false,
            pending_save_copy: false,
            draft_luma: d.luma,
            draft_chroma: d.chroma,
            draft_detail: d.detail,
            draft_strength: d.strength,
            last_image_gen: 0,
            last_synced: d,
            submitted_key: None,
            preview: None,
            worker,
        }
    }

    pub fn sync_into_snapshot(&mut self, snap: &mut UiSnapshot) {
        let image_gen = snap.viewer.image.as_ref().map_or(0, |img| img.generation);
        if image_gen != self.last_image_gen {
            self.last_image_gen = image_gen;
            self.submitted_key = None;
            self.preview = None;
            self.worker.clear();
            self.compare_original = false;
        }
        if snap.denoise != self.last_synced {
            self.draft_luma = snap.denoise.luma;
            self.draft_chroma = snap.denoise.chroma;
            self.draft_detail = snap.denoise.detail;
            self.draft_strength = snap.denoise.strength;
            self.last_synced = snap.denoise.clone();
        }
        let active = snap.viewer.extra_tools_open && snap.viewer.extra_tool == ExtraToolKind::Denoise;
        if active {
            self.rebuild_preview_if_needed(&snap.viewer, &snap.denoise);
            snap.compare_original = self.compare_original;
        } else {
            self.submitted_key = None;
            self.preview = None;
            self.worker.clear();
        }
        snap.denoise_draft_luma = self.draft_luma;
        snap.denoise_draft_chroma = self.draft_chroma;
        snap.denoise_draft_detail = self.draft_detail;
        snap.denoise_draft_strength = self.draft_strength;
        snap.denoise_preview_handle = if self.compare_original { None } else { self.preview.clone() };
    }

    fn rebuild_preview_if_needed(&mut self, viewer: &ViewerState, st: &DenoiseState) {
        let Some(img) = &viewer.image else {
            self.preview = None;
            self.submitted_key = None;
            self.worker.clear();
            return;
        };
        if !st.enabled
            || st.preview_baked
            || self.draft_strength == 0
            || (self.draft_luma == 0 && self.draft_chroma == 0)
        {
            self.preview = None;
            self.submitted_key = None;
            self.worker.clear();
            return;
        }
        if let Some(done) = self.worker.take_completed()
            && done.key.generation == img.generation
            && let Some(out) = done.rgba
        {
            self.preview = Some(Handle::from_rgba(done.width, done.height, out));
        }
        let params = DenoiseParams {
            method: st.method.to_codec(),
            luma: self.draft_luma,
            chroma: self.draft_chroma,
            detail: self.draft_detail,
            strength: self.draft_strength,
        };
        let key = DenoiseCacheKey { generation: img.generation, params };
        if self.submitted_key == Some(key) {
            return;
        }
        self.submitted_key = Some(key);
        self.worker.submit(DenoiseJob {
            key,
            width: img.overview_width.max(1),
            height: img.overview_height.max(1),
            rgba: Arc::clone(&img.rgba8),
        });
    }

    pub fn handle_message(&mut self, msg: DenoiseMsg, snap: &UiSnapshot) -> DenoiseAction {
        match msg {
            DenoiseMsg::Undo => {
                DenoiseAction::Dispatch("denoise.undo".into(), CommandInvocation::new("engine.history.undo", json!({})))
            }
            DenoiseMsg::Redo => {
                DenoiseAction::Dispatch("denoise.redo".into(), CommandInvocation::new("engine.history.redo", json!({})))
            }
            DenoiseMsg::ToggleCompare => {
                self.compare_original = !self.compare_original;
                DenoiseAction::None
            }
            DenoiseMsg::Reset => DenoiseAction::Dispatch(
                "denoise.reset".into(),
                CommandInvocation::new("viewer.denoise.reset", json!({})),
            ),
            DenoiseMsg::AutoEstimate => DenoiseAction::Dispatch(
                "denoise.auto".into(),
                CommandInvocation::new("viewer.denoise.autoEstimate", json!({})),
            ),
            DenoiseMsg::SetMethod(m) => self.dispatch_method(m),
            DenoiseMsg::LumaChanged(v) => {
                self.draft_luma = v.min(100);
                DenoiseAction::None
            }
            DenoiseMsg::LumaRelease => self.dispatch_param("luma", self.draft_luma),
            DenoiseMsg::ChromaChanged(v) => {
                self.draft_chroma = v.min(100);
                DenoiseAction::None
            }
            DenoiseMsg::ChromaRelease => self.dispatch_param("chroma", self.draft_chroma),
            DenoiseMsg::DetailChanged(v) => {
                self.draft_detail = v.min(100);
                DenoiseAction::None
            }
            DenoiseMsg::DetailRelease => self.dispatch_param("detail", self.draft_detail),
            DenoiseMsg::StrengthChanged(v) => {
                self.draft_strength = v.min(100);
                DenoiseAction::None
            }
            DenoiseMsg::StrengthRelease => self.dispatch_param("strength", self.draft_strength),
            DenoiseMsg::SaveCopy => suggested_save(snap),
            DenoiseMsg::SaveOverwrite => {
                if snap.viewer.image.is_none() {
                    DenoiseAction::None
                } else {
                    DenoiseAction::Dispatch(
                        "denoise.save".into(),
                        CommandInvocation::new("viewer.denoise.save", json!({})),
                    )
                }
            }
        }
    }

    fn dispatch_method(&self, method: DenoiseMethodKind) -> DenoiseAction {
        DenoiseAction::Dispatch(
            "denoise.method".into(),
            CommandInvocation::new("viewer.denoise.setParams", json!({ "method": method.as_str() })),
        )
    }

    fn dispatch_param(&self, key: &str, value: u8) -> DenoiseAction {
        DenoiseAction::Dispatch(
            format!("denoise.{key}"),
            CommandInvocation::new("viewer.denoise.setParams", json!({ key: value })),
        )
    }
}

fn suggested_save(snap: &UiSnapshot) -> DenoiseAction {
    let Some(img) = &snap.viewer.image else {
        return DenoiseAction::None;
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
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(format!("{stem}_denoise.{save_ext}")),
        _ => Path::new(&format!("{stem}_denoise.{save_ext}")).to_path_buf(),
    };
    DenoiseAction::OpenSaveCopyDialog {
        suggested_path: suggested.to_string_lossy().into_owned(),
        format: format.into(),
    }
}
