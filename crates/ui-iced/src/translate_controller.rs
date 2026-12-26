//! Local controller (`L6`) for lazy-loaded AI OCR & Translate across Single, Dual (Manga),
//! and Manhwa (Infinite Scroll) modes.
//!
//! Uses `codecs::ocr_translate` (unified JP2/AVIF/HEIC/PNG/JPEG decoder) and `LazyOcrRuntime`
//! (0 ms startup, background warm-up on open, idle auto-unload).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use iced::{Point, Rectangle, Size};
use photon_image_viewer_codecs::{
    LazyOcrRuntime, OcrEngine, OcrTranslateRequest, TranslationBlock, delete_translation_sidecar, download_ocr_models,
    is_ocr_model_downloaded, load_translation_sidecar, run_ocr_and_translate, save_translation_sidecar,
};
use photon_image_viewer_engine::ViewMode;

use crate::reading_controller::ReadingController;
use crate::snapshot::{TranslateMsg, UiSnapshot};

/// Immutable view-model synced into [`UiSnapshot`] for `translate_overlay`.
#[derive(Clone, Debug)]
pub struct TranslateViewData {
    pub engine: OcrEngine,
    pub source_lang: String,
    pub target_lang: String,
    pub ocr_only: bool,
    pub translucent: bool,
    pub model_downloaded: bool,
    pub warmed: bool,
    pub busy: bool,
    pub warming: bool,
    pub downloading: bool,
    pub error: Option<String>,
    pub drag_rect: Option<Rectangle>,
    pub bubbles: Vec<(Rectangle, TranslationBlock)>,
}

impl Default for TranslateViewData {
    fn default() -> Self {
        Self {
            engine: OcrEngine::Tesseract,
            source_lang: "eng".to_string(),
            target_lang: "vi".to_string(),
            ocr_only: false,
            translucent: false,
            model_downloaded: true,
            warmed: true,
            busy: false,
            warming: false,
            downloading: false,
            error: None,
            drag_rect: None,
            bubbles: Vec::new(),
        }
    }
}

/// Async action requested by [`TranslateController`] for `GuiApp` to spawn off-thread.
pub enum TranslateAction {
    None,
    WarmUp(Arc<LazyOcrRuntime>, OcrEngine),
    DownloadModel(OcrEngine),
    RunOcr(Arc<LazyOcrRuntime>, OcrTranslateRequest),
}

pub struct TranslateController {
    runtime: Arc<LazyOcrRuntime>,
    pub engine: OcrEngine,
    pub source_lang: String,
    pub target_lang: String,
    pub ocr_only: bool,
    pub translucent: bool,
    pub busy: bool,
    pub warming: bool,
    pub downloading: bool,
    pub error: Option<String>,
    blocks_by_path: BTreeMap<PathBuf, Vec<TranslationBlock>>,
    loaded_sidecars: BTreeMap<PathBuf, bool>,
    drag_start: Option<Point>,
    drag_current: Option<Point>,
}

impl Default for TranslateController {
    fn default() -> Self {
        Self {
            runtime: Arc::new(LazyOcrRuntime::new()),
            engine: OcrEngine::Tesseract,
            source_lang: "eng".to_string(),
            target_lang: "vi".to_string(),
            ocr_only: false,
            translucent: false,
            busy: false,
            warming: false,
            downloading: false,
            error: None,
            blocks_by_path: BTreeMap::new(),
            loaded_sidecars: BTreeMap::new(),
            drag_start: None,
            drag_current: None,
        }
    }
}

impl TranslateController {
    pub fn on_open(&mut self) -> TranslateAction {
        self.error = None;
        if self.engine != OcrEngine::Tesseract
            && is_ocr_model_downloaded(self.engine)
            && !self.runtime.is_warmed(self.engine)
            && !self.warming
        {
            self.warming = true;
            return TranslateAction::WarmUp(Arc::clone(&self.runtime), self.engine);
        }
        TranslateAction::None
    }

    pub fn unload_all(&mut self) {
        self.runtime.unload_all();
        self.warming = false;
        self.drag_start = None;
        self.drag_current = None;
    }

    pub fn check_idle_unload(&self, auto_unload_secs: u32) {
        if auto_unload_secs > 0 {
            self.runtime.unload_if_idle(Duration::from_secs(u64::from(auto_unload_secs)));
        }
    }

    pub fn sync_into_snapshot(&mut self, snap: &mut UiSnapshot, reading: &ReadingController, bounds: Size) {
        if !snap.ui.ocr_translate_enabled {
            self.unload_all();
            snap.translate = TranslateViewData::default();
            return;
        }
        // Lazily load saved sidecars for currently visible pages.
        let visible_paths = visible_page_paths(snap);
        for path in &visible_paths {
            if !self.loaded_sidecars.contains_key(path) {
                let loaded = load_translation_sidecar(path);
                if !loaded.is_empty() {
                    self.blocks_by_path.insert(path.clone(), loaded);
                }
                self.loaded_sidecars.insert(path.clone(), true);
            }
        }

        let mut bubbles = Vec::new();
        if snap.translate_overlay_open {
            for path in &visible_paths {
                if let Some(list) = self.blocks_by_path.get(path) {
                    for b in list {
                        if let Some(rect) = reading.map_page_rect_to_canvas(snap, bounds, path, [b.x, b.y, b.w, b.h]) {
                            bubbles.push((rect, b.clone()));
                        }
                    }
                }
            }
        }

        let drag_rect = self.active_drag_rect();
        snap.translate = TranslateViewData {
            engine: self.engine,
            source_lang: self.source_lang.clone(),
            target_lang: self.target_lang.clone(),
            ocr_only: self.ocr_only,
            translucent: self.translucent,
            model_downloaded: is_ocr_model_downloaded(self.engine),
            warmed: self.runtime.is_warmed(self.engine),
            busy: self.busy,
            warming: self.warming,
            downloading: self.downloading,
            error: self.error.clone(),
            drag_rect,
            bubbles,
        };
    }

    pub fn handle_message(
        &mut self,
        msg: TranslateMsg,
        snap: &UiSnapshot,
        reading: &ReadingController,
        bounds: Size,
    ) -> TranslateAction {
        match msg {
            TranslateMsg::SetEngine(engine) => {
                self.engine = engine;
                self.error = None;
                if engine != OcrEngine::Tesseract && is_ocr_model_downloaded(engine) && !self.runtime.is_warmed(engine)
                {
                    self.warming = true;
                    return TranslateAction::WarmUp(Arc::clone(&self.runtime), engine);
                }
                TranslateAction::None
            }
            TranslateMsg::SetSourceLang(lang) => {
                self.source_lang = lang;
                TranslateAction::None
            }
            TranslateMsg::SetTargetLang(lang) => {
                self.target_lang = lang;
                TranslateAction::None
            }
            TranslateMsg::SetOcrOnly(ocr_only) => {
                self.ocr_only = ocr_only;
                TranslateAction::None
            }
            TranslateMsg::ToggleTranslucent => {
                self.translucent = !self.translucent;
                TranslateAction::None
            }
            TranslateMsg::WarmUp => {
                if self.warming || self.downloading || self.engine == OcrEngine::Tesseract {
                    return TranslateAction::None;
                }
                self.warming = true;
                self.error = None;
                TranslateAction::WarmUp(Arc::clone(&self.runtime), self.engine)
            }
            TranslateMsg::WarmUpFinished(res) => {
                self.warming = false;
                if let Err(err) = res {
                    self.error = Some(err);
                }
                TranslateAction::None
            }
            TranslateMsg::DownloadModel => {
                if self.downloading || self.engine == OcrEngine::Tesseract {
                    return TranslateAction::None;
                }
                self.downloading = true;
                self.error = None;
                TranslateAction::DownloadModel(self.engine)
            }
            TranslateMsg::DownloadFinished(res) => {
                self.downloading = false;
                match res {
                    Ok(()) => {
                        self.warming = true;
                        TranslateAction::WarmUp(Arc::clone(&self.runtime), self.engine)
                    }
                    Err(err) => {
                        self.error = Some(err);
                        TranslateAction::None
                    }
                }
            }
            TranslateMsg::ScanActivePage => {
                let Some(path) = active_target_path(snap) else {
                    return TranslateAction::None;
                };
                self.start_ocr_request(path, None)
            }
            TranslateMsg::DragStart(pt) => {
                self.drag_start = Some(pt);
                self.drag_current = Some(pt);
                TranslateAction::None
            }
            TranslateMsg::DragMove(pt) => {
                if self.drag_start.is_some() {
                    self.drag_current = Some(pt);
                }
                TranslateAction::None
            }
            TranslateMsg::DragEnd => {
                let rect = self.active_drag_rect();
                self.drag_start = None;
                self.drag_current = None;
                let Some(sel) = rect else {
                    return TranslateAction::None;
                };
                let Some((path, region)) = reading.map_canvas_rect_to_page(snap, bounds, sel) else {
                    return TranslateAction::None;
                };
                self.start_ocr_request(path, Some(region))
            }
            TranslateMsg::OcrFinished { path, replace_all, outcome } => {
                self.busy = false;
                match outcome {
                    Ok(new_blocks) => {
                        self.error = None;
                        if replace_all {
                            self.blocks_by_path.insert(path, new_blocks);
                        } else {
                            self.blocks_by_path.entry(path).or_default().extend(new_blocks);
                        }
                    }
                    Err(err) => {
                        self.error = Some(err);
                    }
                }
                TranslateAction::None
            }
            TranslateMsg::SaveSidecar => {
                if let Some(path) = active_target_path(snap)
                    && let Some(blocks) = self.blocks_by_path.get(&path)
                {
                    if let Err(err) = save_translation_sidecar(&path, blocks) {
                        self.error = Some(err.to_string());
                    } else {
                        self.error = None;
                    }
                }
                TranslateAction::None
            }
            TranslateMsg::ClearPage => {
                for path in visible_page_paths(snap) {
                    self.blocks_by_path.remove(&path);
                    let _ = delete_translation_sidecar(&path);
                }
                self.error = None;
                TranslateAction::None
            }
        }
    }

    fn start_ocr_request(&mut self, path: PathBuf, region: Option<[u32; 4]>) -> TranslateAction {
        if self.busy {
            return TranslateAction::None;
        }
        self.busy = true;
        self.error = None;
        let req = OcrTranslateRequest {
            path,
            region,
            engine: self.engine,
            source_lang: self.source_lang.clone(),
            target_lang: if self.ocr_only { String::new() } else { self.target_lang.clone() },
        };
        TranslateAction::RunOcr(Arc::clone(&self.runtime), req)
    }

    fn active_drag_rect(&self) -> Option<Rectangle> {
        let (a, b) = (self.drag_start?, self.drag_current?);
        let x = a.x.min(b.x);
        let y = a.y.min(b.y);
        let w = (a.x - b.x).abs();
        let h = (a.y - b.y).abs();
        (w >= 6.0 && h >= 6.0).then_some(Rectangle::new(Point::new(x, y), Size::new(w, h)))
    }
}

pub fn run_download_ocr_task(engine: OcrEngine) -> Result<(), String> {
    download_ocr_models(engine).map_err(|e| e.to_string())
}

pub fn run_warmup_ocr_task(runtime: Arc<LazyOcrRuntime>, engine: OcrEngine) -> Result<(), String> {
    runtime.warm_up(engine).map_err(|e| e.to_string())
}

pub fn run_ocr_task(
    runtime: Arc<LazyOcrRuntime>,
    req: OcrTranslateRequest,
) -> (PathBuf, bool, Result<Vec<TranslationBlock>, String>) {
    let replace_all = req.region.is_none();
    let path = req.path.clone();
    let outcome = run_ocr_and_translate(&runtime, &req).map_err(|e| e.to_string());
    (path, replace_all, outcome)
}

fn active_target_path(snap: &UiSnapshot) -> Option<PathBuf> {
    if snap.viewer.view_mode == ViewMode::Single {
        snap.viewer.image.as_ref().map(|im| im.path.clone())
    } else {
        snap.reading
            .quads
            .first()
            .map(|q| q.path.clone())
            .or_else(|| snap.viewer.image.as_ref().map(|im| im.path.clone()))
    }
}

fn visible_page_paths(snap: &UiSnapshot) -> Vec<PathBuf> {
    if snap.viewer.view_mode == ViewMode::Single {
        snap.viewer.image.as_ref().map_or_else(Vec::new, |im| vec![im.path.clone()])
    } else {
        let mut out: Vec<PathBuf> = snap.reading.quads.iter().map(|q| q.path.clone()).collect();
        if out.is_empty()
            && let Some(im) = &snap.viewer.image
        {
            out.push(im.path.clone());
        }
        out
    }
}

#[allow(dead_code)]
fn _path_ref(p: &Path) -> &Path {
    p
}
