//! `iced` + `wgpu` viewer shell (`L6`) with single embedded Noto Sans font (no system `fontdb`).

mod ai_tools_controller;
mod color_adjust_controller;
pub mod components;
mod denoise_controller;
mod preview_worker;
mod quick_edit_controller;
pub mod reading_controller;
pub mod snapshot;
pub mod translate_controller;

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iced::futures::Stream;
use iced::futures::sink::SinkExt;
use iced::widget::image::Handle;
use iced::widget::{column, container, mouse_area, opaque, row, space, stack};
use iced::{
    Color, Element, Event, Length, Point, Size, Subscription, Task, Theme, clipboard, event, keyboard, mouse, stream,
    window,
};
use photon_image_viewer_automation::{LiveControlServer, SharedSession};
use photon_image_viewer_codecs::ThumbnailCoordinator;
pub use photon_image_viewer_engine::BUILD_VERSION;
use photon_image_viewer_engine::{
    AppSettings, BgEngineKind, BgPreviewMode, CommandInvocation, CommandSource, ExtraToolKind, LoadStatus,
    QuickEditPipeline, Session, StartupWindowFit, TILE_CONTENT_PX, apply_quick_edit_rgba, choose_lod,
    compute_startup_window_size, download_lama_model, download_onnx_model, enable_async_decode, remove_background_rgba,
    remove_gemini_watermark_rgba, remove_watermarks_rgba, resolve_startup_path,
};
use photon_image_viewer_system_dialog::{
    SystemClipboard, SystemDialogKind, SystemDialogManager, SystemDialogSpec, run_open_file_async, run_open_with_async,
    run_save_file_async, sanitize_straight_rgba8,
};
use photon_image_viewer_ui_iced_kit::{
    ADWAITA_SANS_REGULAR, DebugScreenshotOutcome, KitEvent, NOTO_SERIF_REGULAR, WindowChromeConfig,
    WindowChromeMetrics, app_icon_handle, app_window_icon, capture_window_screenshot_task, detect_window_chrome_config,
    effective_ui_scale_multiplier, handle_window_chrome_event, resolve_ui_scale, system_font_scale_subscription,
    theme::ThemeTokens, ui_font, unified_header_right_inset, wrap_with_window_frame,
};
pub use photon_image_viewer_ui_iced_kit::{DEFAULT_FONT, NOTO_SANS_REGULAR, image_stage, kit, pill, theme};
use photon_image_viewer_ui_kit::{
    DialogMetrics, NavKeyAction, ShortcutAction, ShortcutKey, ShortcutModifiers, build_app_menu,
    build_canvas_context_menu, compute_context_entries_width, resolve_viewer_shortcut,
};
use serde_json::json;

use crate::ai_tools_controller::{AiSaveTarget, AiToolAction, AiToolsController};
use crate::color_adjust_controller::{ColorAdjustAction, ColorAdjustController};
use crate::denoise_controller::{DenoiseAction, DenoiseController};
use crate::quick_edit_controller::{QuickEditAction, QuickEditController};
use crate::reading_controller::ReadingController;
use crate::snapshot::{
    BgRemoveMsg, ThumbHandleMap, TileEntry, TileHandleMap, TileKey, TranslateMsg, UiMessage, UiSnapshot, ViewModeMsg,
    WatermarkMsg,
};
use crate::translate_controller::{
    TranslateAction, TranslateController, run_download_ocr_task, run_ocr_task, run_warmup_ocr_task,
};

const MAX_ICED_CACHED_TILES: usize = 64;
const DEFAULT_SIDEBAR_WIDTH: f32 = 340.0;
const MIN_SIDEBAR_WIDTH: f32 = 260.0;

/// Launches the `iced` + `wgpu` image viewer backed by Engine Core.
pub fn run_gui(
    control_port: u16,
    initial_file: Option<PathBuf>,
    start_time: Instant,
    bench_exit: bool,
) -> iced::Result {
    let initial_file = initial_file.map(|p| resolve_startup_path(&p));
    let has_initial_file = initial_file.is_some();
    let settings = AppSettings::load_default();
    let init_dims = match settings.startup_fit {
        StartupWindowFit::AutoFit => {
            compute_startup_window_size(initial_file.as_deref(), [720.0, 480.0], [1400.0, 920.0])
        }
        StartupWindowFit::FixedSize => [1080.0, 720.0],
        StartupWindowFit::Maximized => [1280.0, 800.0],
    };

    // Start async image decode immediately so decoding runs concurrently with wgpu/window setup.
    let wake_tx_slot: Arc<Mutex<Option<iced::futures::channel::mpsc::Sender<u64>>>> = Arc::new(Mutex::new(None));
    let wake_slot = Arc::clone(&wake_tx_slot);
    let wake_fn: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        if let Ok(guard) = wake_slot.lock()
            && let Some(tx) = &*guard
        {
            let mut sender = tx.clone();
            let _ = sender.try_send(0);
        }
    });
    let thumb_coord = Arc::new(ThumbnailCoordinator::new(Arc::clone(&wake_fn)));
    let session = Arc::new(Mutex::new(Session::viewer_desktop()));
    enable_async_decode(&session, Arc::clone(&wake_fn));
    if let Some(path) = initial_file
        && let Ok(mut guard) = session.lock()
    {
        let _ =
            guard.execute_from(CommandSource::Cli, CommandInvocation::new("viewer.openFile", json!({ "path": path })));
    }

    let boot_font = session
        .lock()
        .ok()
        .and_then(|g| g.slot::<photon_image_viewer_engine::UiState>().ok().map(|u| u.appearance.font_family))
        .unwrap_or_default();
    iced::daemon(
        move || {
            GuiApp::boot(
                Arc::clone(&session),
                Arc::clone(&wake_tx_slot),
                Arc::clone(&wake_fn),
                Arc::clone(&thumb_coord),
                control_port,
                has_initial_file,
                init_dims,
                start_time,
                bench_exit,
            )
        },
        GuiApp::update,
        GuiApp::view,
    )
    .font(NOTO_SANS_REGULAR)
    .font(ADWAITA_SANS_REGULAR)
    .font(NOTO_SERIF_REGULAR)
    .default_font(ui_font(boot_font))
    .title(GuiApp::title)
    .theme(GuiApp::theme)
    .style(GuiApp::style)
    .scale_factor(GuiApp::scale_factor)
    .subscription(GuiApp::subscription)
    .run()
}

struct GuiApp {
    session: SharedSession,
    wake_tx_slot: Arc<Mutex<Option<iced::futures::channel::mpsc::Sender<u64>>>>,
    thumb_coord: Arc<ThumbnailCoordinator>,
    thumb_handles: ThumbHandleMap,
    last_thumb_epoch: u64,
    snapshot: UiSnapshot,
    control_port: u16,
    control_server: Option<LiveControlServer>,
    windows: BTreeMap<window::Id, u64>,
    has_initial_file: bool,
    window_size: Size,
    maximized: bool,
    ui_scale_factor: f32,
    chrome: WindowChromeConfig,
    app_icon: Option<Handle>,
    last_titlebar_click: Option<Instant>,
    tile_handles: TileHandleMap,
    tile_lru: VecDeque<TileKey>,
    rpc_tx: Option<iced::futures::channel::mpsc::Sender<u64>>,
    last_open_request_seq: u64,
    last_open_with_request_seq: u64,
    last_fullscreen: bool,
    dragging: bool,
    drag_cursor: Option<Point>,
    canvas_pointer: Option<Point>,
    dialog_dragging: bool,
    dialog_drag_cursor: Option<Point>,
    dialog_pos: Option<[f32; 2]>,
    dialog_resizing: bool,
    dialog_resize_cursor: Option<Point>,
    dialog_size: Option<[f32; 2]>,
    sidebar_width: f32,
    sidebar_collapsed: bool,
    sidebar_resizing: bool,
    sidebar_resize_cursor: Option<Point>,
    quick_edit: QuickEditController,
    denoise: DenoiseController,
    color_adjust: ColorAdjustController,
    ai_tools: AiToolsController,
    reading: ReadingController,
    translate: TranslateController,
    view_mode_popover_open: bool,
    translate_overlay_open: bool,
    last_dialog_id: Option<u64>,
    system_dialogs: SystemDialogManager,
    system_clipboard: SystemClipboard,
    pending_save_field: Option<(u64, String)>,
    pending_open_field: Option<(u64, String)>,
    context_menu: Option<Point>,
    app_menu_open: bool,
    top_bar_hovered: bool,
    bottom_bar_hovered: bool,
    start_time: Instant,
    decode_ms: Option<f64>,
    ready_ms: Option<f64>,
    bench_exit: bool,
    frame_count: u32,
    active_screenshot_id: Option<u64>,
}

impl GuiApp {
    #[allow(clippy::too_many_arguments)]
    fn boot(
        session: SharedSession,
        wake_tx_slot: Arc<Mutex<Option<iced::futures::channel::mpsc::Sender<u64>>>>,
        wake_fn: Arc<dyn Fn() + Send + Sync>,
        thumb_coord: Arc<ThumbnailCoordinator>,
        control_port: u16,
        has_initial_file: bool,
        init_dims: [f32; 2],
        start_time: Instant,
        bench_exit: bool,
    ) -> (Self, Task<UiMessage>) {
        let snapshot = session.lock().map_or_else(
            |_| UiSnapshot::default(),
            |g| UiSnapshot::from_session(&g, None, BTreeMap::new(), &BTreeMap::new(), None, None, None),
        );
        let decode_ms = (has_initial_file && snapshot.viewer.load_status == LoadStatus::Ready)
            .then(|| start_time.elapsed().as_secs_f64() * 1000.0);

        let chrome = detect_window_chrome_config();
        let (native_id, open_task) = window::open(window_settings(init_dims, chrome.custom_titlebar));
        let mut windows = BTreeMap::new();
        if let Some(first) = snapshot.ui.windows.first() {
            windows.insert(native_id, first.id);
        }

        let last_open_request_seq = snapshot.viewer.open_request_seq;
        let last_open_with_request_seq = snapshot.viewer.open_with_request_seq;
        let last_fullscreen = snapshot.viewer.fullscreen;
        let last_dialog_id = snapshot.ui.dialogs.last().map(|d| d.id);
        let last_thumb_epoch = snapshot.viewer.playlist_epoch;
        let mut translate = TranslateController::default();
        if let Ok(guard) = session.lock()
            && let Ok(settings) = guard.slot::<AppSettings>()
        {
            if let Some(eng) = photon_image_viewer_codecs::OcrEngine::from_id(settings.ocr_default_engine.as_str()) {
                translate.engine = eng;
            }
            if !settings.ocr_source_lang.trim().is_empty() {
                translate.source_lang = settings.ocr_source_lang.clone();
            }
            if !settings.ocr_target_lang.trim().is_empty() {
                translate.target_lang = settings.ocr_target_lang.clone();
            }
        }
        let app = Self {
            session,
            wake_tx_slot,
            thumb_coord,
            thumb_handles: BTreeMap::new(),
            last_thumb_epoch,
            snapshot,
            control_port,
            control_server: None,
            windows,
            has_initial_file,
            window_size: Size::new(init_dims[0], init_dims[1]),
            maximized: false,
            ui_scale_factor: effective_ui_scale_multiplier(),
            chrome,
            app_icon: app_icon_handle(),
            last_titlebar_click: None,
            tile_handles: BTreeMap::new(),
            tile_lru: VecDeque::new(),
            rpc_tx: None,
            last_open_request_seq,
            last_open_with_request_seq,
            last_fullscreen,
            dragging: false,
            drag_cursor: None,
            canvas_pointer: None,
            dialog_dragging: false,
            dialog_drag_cursor: None,
            dialog_pos: None,
            dialog_resizing: false,
            dialog_resize_cursor: None,
            dialog_size: None,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            sidebar_collapsed: false,
            sidebar_resizing: false,
            sidebar_resize_cursor: None,
            quick_edit: QuickEditController::default(),
            denoise: DenoiseController::new(Arc::clone(&wake_fn)),
            color_adjust: ColorAdjustController::default(),
            ai_tools: AiToolsController::new(Arc::clone(&wake_fn)),
            reading: ReadingController::new(wake_fn),
            translate,
            view_mode_popover_open: false,
            translate_overlay_open: false,
            last_dialog_id,
            system_dialogs: SystemDialogManager::new(),
            system_clipboard: SystemClipboard::new(),
            pending_save_field: None,
            pending_open_field: None,
            context_menu: None,
            app_menu_open: false,
            top_bar_hovered: false,
            bottom_bar_hovered: false,
            start_time,
            decode_ms,
            ready_ms: None,
            bench_exit,
            frame_count: 0,
            active_screenshot_id: None,
        };
        (app, open_task.map(UiMessage::WindowOpened))
    }

    fn title(&self, native_id: window::Id) -> String {
        let _ = native_id;
        self.snapshot.window_title()
    }

    fn theme(&self, _native_id: window::Id) -> Theme {
        ThemeTokens::from_appearance(self.snapshot.ui.theme, self.snapshot.ui.appearance).to_iced_theme()
    }

    fn style(&self, _theme: &Theme) -> iced::theme::Style {
        let tokens = ThemeTokens::from_appearance(self.snapshot.ui.theme, self.snapshot.ui.appearance);
        let transparent = self.chrome.custom_titlebar && !self.snapshot.viewer.fullscreen && !self.maximized;
        iced::theme::Style {
            background_color: if transparent { Color::TRANSPARENT } else { tokens.background },
            text_color: tokens.text,
        }
    }

    fn scale_factor(&self, _native_id: window::Id) -> f32 {
        resolve_ui_scale(self.snapshot.ui.appearance.ui_scale, self.ui_scale_factor)
    }

    fn subscription(&self) -> Subscription<UiMessage> {
        let mut subs = vec![
            Subscription::run(rpc_wakeup_stream),
            system_font_scale_subscription().map(UiMessage::SystemScaleChanged),
            window::close_events().map(UiMessage::WindowClosed),
            window::resize_events().map(|(id, size)| UiMessage::WindowResized(id, size)),
            event::listen_with(|ev, _, id| match ev {
                Event::Window(window::Event::Rescaled(_)) => Some(UiMessage::WindowRescaled(id)),
                _ => None,
            }),
        ];
        if self.snapshot.viewer.playing {
            subs.push(Subscription::run(slideshow_tick_stream));
        }
        if self.dragging || self.dialog_dragging || self.dialog_resizing || self.sidebar_resizing {
            subs.push(event::listen_with(|ev, _, _| match ev {
                Event::Mouse(mouse::Event::CursorMoved { position }) => Some(UiMessage::GlobalPointerMove(position)),
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    Some(UiMessage::GlobalPointerReleased)
                }
                _ => None,
            }));
        } else if self.snapshot.ui.auto_hide_toolbar {
            subs.push(event::listen_with(|ev, _, _| match ev {
                Event::Mouse(mouse::Event::CursorMoved { position }) => Some(UiMessage::AutoHidePointerMove(position)),
                Event::Mouse(mouse::Event::CursorLeft) => Some(UiMessage::AutoHidePointerExit),
                _ => None,
            }));
        }
        subs.push(event::listen_with(|ev, status, _| {
            let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, repeat, .. }) = ev else {
                return None;
            };
            let sc_key = map_iced_key(&key)?;
            let sc_mods =
                ShortcutModifiers { command: modifiers.command(), shift: modifiers.shift(), alt: modifiers.alt() };
            let action = resolve_viewer_shortcut(sc_key, sc_mods)?;
            if !matches!(action, ShortcutAction::DismissOverlayOrFullscreen) && status == event::Status::Captured {
                return None;
            }
            Some(UiMessage::ShortcutPressed { action, repeat })
        }));
        if self.bench_exit {
            subs.push(window::frames().map(|_| UiMessage::FrameTick));
        }
        Subscription::batch(subs)
    }

    fn update(&mut self, msg: UiMessage) -> Task<UiMessage> {
        let locked = self.snapshot.is_ui_locked() || self.system_dialogs.is_open();
        match msg {
            UiMessage::RpcWakeReady(tx) => self.start_control_server(tx),
            UiMessage::EngineUpdated(_) => self.sync_from_engine(),
            UiMessage::ToggleWidgetCard(id) => self.handle_toggle_widget_card(id, locked),
            UiMessage::ViewMode(msg) => self.handle_view_mode_message(msg, locked),
            UiMessage::ToggleTranslateOverlay => self.handle_toggle_translate_overlay(locked),
            UiMessage::Translate(msg) => self.handle_translate_message(msg, locked),
            UiMessage::Kit(ev) => self.handle_kit_event(ev, locked),
            UiMessage::QuickEdit(msg) => {
                if locked {
                    return Task::none();
                }
                self.dismiss_menus();
                let action = self.quick_edit.handle_message(msg, &self.snapshot);
                self.execute_quick_edit_action(action)
            }
            UiMessage::Gemini(msg) => {
                if locked {
                    return Task::none();
                }
                self.dismiss_menus();
                let action = self.quick_edit.handle_gemini_message(msg, &self.snapshot);
                self.execute_quick_edit_action(action)
            }
            UiMessage::Denoise(msg) => {
                if self.snapshot.is_ui_locked() {
                    return Task::none();
                }
                let action = self.denoise.handle_message(msg, &self.snapshot);
                self.execute_denoise_action(action)
            }
            UiMessage::ColorAdjust(msg) => self.handle_color_adjust_message(msg, locked),
            UiMessage::BgRemove(msg) => {
                if locked {
                    return Task::none();
                }
                self.dismiss_menus();
                let action = self.ai_tools.handle_bg_message(msg, &self.snapshot);
                self.execute_ai_tool_action(action)
            }
            UiMessage::Watermark(msg) => {
                if locked {
                    return Task::none();
                }
                self.dismiss_menus();
                let action = self.ai_tools.handle_wm_message(msg, &self.snapshot);
                self.execute_ai_tool_action(action)
            }
            UiMessage::SelectPlaylist { window_id, index } => {
                if locked {
                    return Task::none();
                }
                self.dismiss_menus();
                let cmd = CommandInvocation::new("viewer.nav.select", json!({ "index": index }));
                self.dispatch_gui(format!("win:{window_id}"), format!("filmstrip:{index}"), cmd)
            }
            UiMessage::OpenContextMenu => {
                if !locked && let Some(p) = self.canvas_pointer {
                    self.app_menu_open = false;
                    self.snapshot.app_menu_open = false;
                    let top_offset = if !self.is_overlay_auto_hide() && self.is_top_bar_visible() {
                        WindowChromeMetrics::standard().total_top_inset()
                    } else {
                        0.0
                    };
                    let anchor = Point::new(p.x, p.y + top_offset);
                    self.context_menu = Some(anchor);
                    self.snapshot.context_menu = Some(anchor);
                }
                Task::none()
            }
            UiMessage::ToggleAppMenu => {
                if !locked {
                    let next = !self.app_menu_open;
                    self.context_menu = None;
                    self.snapshot.context_menu = None;
                    self.app_menu_open = next;
                    self.snapshot.app_menu_open = next;
                }
                Task::none()
            }
            UiMessage::ToggleExtraTools => self.handle_toggle_extra_tools(locked),
            UiMessage::SelectExtraTool(tool) => {
                if locked {
                    return Task::none();
                }
                self.dismiss_menus();
                self.dispatch_gui(
                    "win:1".to_string(),
                    "viewer.extra_tools.select".to_string(),
                    CommandInvocation::new("viewer.extraTools.select", json!({ "tool": tool.as_str() })),
                )
            }
            UiMessage::ToggleSidebarCollapse => self.handle_toggle_sidebar_collapse(locked),
            UiMessage::DockSelectExtraTool(tool) => self.handle_dock_select_extra_tool(tool, locked),
            UiMessage::DockSelectTranslate => self.handle_dock_select_translate(locked),
            UiMessage::SidebarResizeStart => {
                if !locked {
                    self.dismiss_menus();
                    self.sidebar_resizing = true;
                    self.sidebar_resize_cursor = None;
                }
                Task::none()
            }
            UiMessage::ShortcutPressed { action, repeat } => self.handle_shortcut(action, repeat, locked),
            UiMessage::AutoHidePointerMove(pos) => {
                let inset = self.frame_inset();
                if pos.y <= inset + 48.0 {
                    self.top_bar_hovered = true;
                } else if pos.y > inset + 60.0 {
                    self.top_bar_hovered = false;
                }
                let status_h = if self.snapshot.ui.show_status_bar { 28.0 } else { 0.0 };
                let bottom_edge = self.window_size.height - inset - status_h;
                if pos.y >= bottom_edge - 64.0 {
                    self.bottom_bar_hovered = true;
                } else if pos.y < bottom_edge - 76.0 {
                    self.bottom_bar_hovered = false;
                }
                Task::none()
            }
            UiMessage::AutoHidePointerExit => {
                self.top_bar_hovered = false;
                self.bottom_bar_hovered = false;
                Task::none()
            }
            UiMessage::CanvasScroll(delta) => {
                if locked {
                    Task::none()
                } else {
                    self.dismiss_menus();
                    self.handle_scroll(delta)
                }
            }
            UiMessage::ScrollbarSeek(ratio) => {
                if locked {
                    Task::none()
                } else {
                    self.dismiss_menus();
                    self.handle_scrollbar_seek(ratio)
                }
            }
            UiMessage::FilmstripScroll(delta) => {
                if locked {
                    Task::none()
                } else {
                    let step_x = match delta {
                        mouse::ScrollDelta::Lines { x, y } => -(x + y) * 72.0,
                        mouse::ScrollDelta::Pixels { x, y } => -(x + y),
                    };
                    if step_x.abs() < f32::EPSILON {
                        Task::none()
                    } else {
                        iced::widget::operation::scroll_by(
                            iced::widget::Id::new(components::canvas_view::FILMSTRIP_SCROLL_ID),
                            iced::widget::scrollable::AbsoluteOffset { x: step_x, y: 0.0 },
                        )
                    }
                }
            }
            UiMessage::CanvasDragStart => self.handle_canvas_drag_start(locked),
            UiMessage::CanvasPointerMove(pos) => self.handle_canvas_pointer_move(pos, locked),
            UiMessage::CanvasPointerExit => {
                self.canvas_pointer = None;
                self.snapshot.canvas_pointer = None;
                if !self.quick_edit.is_crop_dragging() {
                    self.quick_edit.crop_hover_handle = None;
                    self.snapshot.crop_hover_handle = None;
                }
                Task::none()
            }
            UiMessage::CanvasDragEnd => self.handle_canvas_drag_end(),
            UiMessage::GlobalPointerMove(pos) => self.handle_global_pointer_move(pos),
            UiMessage::GlobalPointerReleased => {
                self.dialog_dragging = false;
                self.dialog_drag_cursor = None;
                self.dialog_resizing = false;
                self.dialog_resize_cursor = None;
                self.sidebar_resizing = false;
                self.sidebar_resize_cursor = None;
                self.handle_canvas_drag_end()
            }
            UiMessage::DialogLivePreviewToggled { window_id, dialog_id, enabled } => {
                let control_id = format!("dialog:{dialog_id}.live_preview");
                let cmd = CommandInvocation::new(
                    "ui.dialog.setLivePreview",
                    json!({ "dialog_id": dialog_id, "enabled": enabled }),
                );
                self.dispatch_gui(format!("win:{window_id}"), control_id, cmd)
            }
            UiMessage::DialogCancel { window_id, dialog_id } => {
                let control_id = format!("dialog:{dialog_id}.cancel");
                let cmd = CommandInvocation::new("ui.dialog.cancel", json!({ "dialog_id": dialog_id }));
                self.dispatch_gui(format!("win:{window_id}"), control_id, cmd)
            }
            UiMessage::DismissNotices { window_id } => {
                if locked {
                    return Task::none();
                }
                self.dispatch_gui(
                    format!("win:{window_id}"),
                    "notice.dismiss".to_string(),
                    CommandInvocation::new("ui.notice.clear", json!({})),
                )
            }
            UiMessage::FilePicked(res) => self.handle_file_picked(res),
            UiMessage::OpenWithDone(res) => {
                if let Err(err) = res {
                    let msg = self.snapshot.ui.tr("viewer.open_with.failed").replace("{error}", &err);
                    let cmd = CommandInvocation::new("ui.notice.push", json!({ "message": msg }));
                    return self.dispatch_gui("win:1".to_string(), "open_with".to_string(), cmd);
                }
                Task::none()
            }
            UiMessage::SlideshowTick => {
                let cmd = CommandInvocation::new("viewer.slideshow.tick", json!({}));
                self.dispatch_gui("win:1".to_string(), "slideshow".to_string(), cmd)
            }
            UiMessage::DebugScreenshotDone(outcome) => self.finish_debug_screenshot(outcome),
            UiMessage::WindowOpened(id) => {
                if self.ready_ms.is_none() {
                    let ms = self.start_time.elapsed().as_secs_f64() * 1000.0;
                    self.ready_ms = Some(ms);
                    eprintln!("[startup] photon-image-viewer-gui (iced+wgpu) window ready in {ms:.2} ms");
                }
                window::is_maximized(id).map(UiMessage::WindowMaximized)
            }
            UiMessage::WindowResized(id, size) => {
                self.window_size = size;
                self.update_visible_tiles();
                self.snapshot.tile_handles = self.tile_handles.clone();
                window::is_maximized(id).map(UiMessage::WindowMaximized)
            }
            UiMessage::WindowMaximized(maximized) => {
                self.maximized = maximized;
                Task::none()
            }
            UiMessage::WindowRescaled(id) => window::size(id).map(move |size| UiMessage::WindowResized(id, size)),
            UiMessage::SystemScaleChanged(scale) => {
                if (self.ui_scale_factor - scale).abs() > 0.001 {
                    self.ui_scale_factor = scale;
                    return window::oldest().then(|id| match id {
                        Some(wid) => window::size(wid).map(move |size| UiMessage::WindowResized(wid, size)),
                        None => Task::none(),
                    });
                }
                Task::none()
            }
            UiMessage::WindowChrome(native_id, ev) => {
                let chrome_task =
                    handle_window_chrome_event(ev, &self.chrome, &mut self.last_titlebar_click, native_id);
                Task::batch([chrome_task, window::is_maximized(native_id).map(UiMessage::WindowMaximized)])
            }
            UiMessage::FrameTick => {
                self.frame_count = self.frame_count.saturating_add(1);
                let ready_to_exit = !self.has_initial_file
                    || matches!(self.snapshot.viewer.load_status, LoadStatus::Ready | LoadStatus::Error);
                if self.bench_exit && ready_to_exit && self.frame_count >= 2 {
                    let displayed_ms = self.start_time.elapsed().as_secs_f64() * 1000.0;
                    let ready_ms = self.ready_ms.unwrap_or(displayed_ms);
                    let decode_ms = self.decode_ms.unwrap_or(ready_ms);
                    println!(
                        "{{\"app\":\"iced+wgpu\",\"decode_ms\":{:.2},\"ready_ms\":{:.2},\"displayed_ms\":{:.2}}}",
                        decode_ms, ready_ms, displayed_ms
                    );
                    return iced::exit();
                }
                Task::none()
            }
            UiMessage::WindowClosed(native_id) => self.handle_window_closed(native_id),
        }
    }

    fn handle_shortcut(&mut self, action: ShortcutAction, repeat: bool, locked: bool) -> Task<UiMessage> {
        match action {
            ShortcutAction::DismissOverlayOrFullscreen if !repeat => {
                if self.context_menu.is_some() || self.app_menu_open || self.view_mode_popover_open {
                    self.dismiss_menus();
                    Task::none()
                } else if self.translate_overlay_open {
                    self.translate_overlay_open = false;
                    self.snapshot.translate_overlay_open = false;
                    Task::none()
                } else if let Some(dlg) = self.snapshot.ui.dialogs.last() {
                    let id = dlg.id;
                    self.dispatch_gui(
                        "win:1".to_string(),
                        "key.escape".to_string(),
                        CommandInvocation::new("ui.dialog.cancel", json!({ "dialog_id": id })),
                    )
                } else if self.snapshot.viewer.fullscreen {
                    self.dispatch_gui(
                        "win:1".to_string(),
                        "key.escape".to_string(),
                        CommandInvocation::new("viewer.fullscreen.toggle", json!({})),
                    )
                } else {
                    Task::none()
                }
            }
            ShortcutAction::Nav(nav) if !locked => {
                let allow_repeat = matches!(
                    nav,
                    NavKeyAction::Up | NavKeyAction::Down | NavKeyAction::PageUp | NavKeyAction::PageDown
                );
                if repeat && !allow_repeat {
                    return Task::none();
                }
                self.dismiss_menus();
                self.handle_nav_key(nav)
            }
            ShortcutAction::Command { control_id, command_id } if !locked => {
                let allow_repeat =
                    matches!(command_id, "viewer.zoom.in" | "viewer.zoom.out" | "viewer.nav.prev" | "viewer.nav.next");
                if repeat && !allow_repeat {
                    return Task::none();
                }
                self.dismiss_menus();
                if let Some(task) = self.maybe_intercept_reading_command(control_id.as_ref(), command_id.as_ref()) {
                    return task;
                }
                let mut tasks = Vec::new();
                if command_id == "viewer.copyPath"
                    && let Some(img) = &self.snapshot.viewer.image
                {
                    tasks.push(clipboard::write(img.path.to_string_lossy().into_owned()));
                } else if command_id == "viewer.copyImage" {
                    self.copy_active_image_to_clipboard();
                }
                tasks.push(self.dispatch_gui(
                    "win:1".to_string(),
                    control_id.to_string(),
                    CommandInvocation::new(command_id, json!({})),
                ));
                Task::batch(tasks)
            }
            _ => Task::none(),
        }
    }

    fn execute_quick_edit_action(&mut self, action: QuickEditAction) -> Task<UiMessage> {
        match action {
            QuickEditAction::None => {
                self.quick_edit.sync_into_snapshot(&mut self.snapshot);
                Task::none()
            }
            QuickEditAction::Dispatch(ctrl, cmd) => self.dispatch_gui("win:1".to_string(), ctrl, cmd),
            QuickEditAction::OpenSaveCopyDialog { suggested_path, format, for_gemini } => {
                if let Some(id) = self.system_dialogs.begin(SystemDialogKind::SaveFile) {
                    if for_gemini {
                        self.quick_edit.pending_gemini_save_copy = true;
                    } else {
                        self.quick_edit.pending_save_copy = true;
                    }
                    let spec = SystemDialogSpec::viewer_export(&suggested_path, &format);
                    return Task::perform(run_save_file_async(id, spec), UiMessage::FilePicked);
                }
                Task::none()
            }
        }
    }

    fn execute_denoise_action(&mut self, action: DenoiseAction) -> Task<UiMessage> {
        match action {
            DenoiseAction::None => {
                self.denoise.sync_into_snapshot(&mut self.snapshot);
                Task::none()
            }
            DenoiseAction::Dispatch(ctrl, cmd) => self.dispatch_gui("win:1".to_string(), ctrl, cmd),
            DenoiseAction::OpenSaveCopyDialog { suggested_path, format } => {
                if let Some(id) = self.system_dialogs.begin(SystemDialogKind::SaveFile) {
                    self.denoise.pending_save_copy = true;
                    let spec = SystemDialogSpec::viewer_export(&suggested_path, &format);
                    return Task::perform(run_save_file_async(id, spec), UiMessage::FilePicked);
                }
                Task::none()
            }
        }
    }

    fn handle_nav_key(&mut self, nav: NavKeyAction) -> Task<UiMessage> {
        let [cw, ch] = self.canvas_size();
        let bounds = Size::new(cw, ch);
        let len = self.snapshot.viewer.playlist.len();
        match self.snapshot.viewer.view_mode {
            photon_image_viewer_engine::ViewMode::ManhwaScroll => {
                let next_idx = match nav {
                    NavKeyAction::Up => self.reading.scroll_manhwa(-120.0, &self.snapshot, bounds),
                    NavKeyAction::Down => self.reading.scroll_manhwa(120.0, &self.snapshot, bounds),
                    NavKeyAction::PageUp => self.reading.scroll_manhwa(-(ch * 0.85), &self.snapshot, bounds),
                    NavKeyAction::PageDown => self.reading.scroll_manhwa(ch * 0.85, &self.snapshot, bounds),
                    NavKeyAction::Home => self.reading.scroll_manhwa_to_top(&self.snapshot, bounds),
                    NavKeyAction::End => self.reading.scroll_manhwa_to_bottom(&self.snapshot, bounds),
                };
                self.reading.sync_into_snapshot(&mut self.snapshot, bounds);
                if self.translate_overlay_open {
                    self.translate.sync_into_snapshot(&mut self.snapshot, &self.reading, bounds);
                }
                if let Some(index) = next_idx {
                    let cmd = CommandInvocation::new("viewer.nav.select", json!({ "index": index }));
                    return self.dispatch_gui("win:1".to_string(), "manhwa.nav".to_string(), cmd);
                }
                Task::none()
            }
            photon_image_viewer_engine::ViewMode::DualSpread => {
                let draw_h = self.snapshot.reading.quads.iter().map(|q| q.rect.height).fold(0.0_f32, f32::max);
                match nav {
                    NavKeyAction::Home if len > 0 => self.dispatch_gui(
                        "win:1".to_string(),
                        "key.home".to_string(),
                        CommandInvocation::new("viewer.nav.select", json!({ "index": 0 })),
                    ),
                    NavKeyAction::End if len > 0 => self.dispatch_gui(
                        "win:1".to_string(),
                        "key.end".to_string(),
                        CommandInvocation::new("viewer.nav.select", json!({ "index": len - 1 })),
                    ),
                    NavKeyAction::Up if draw_h > ch + 2.0 => self.dispatch_view_only(
                        "win:1".to_string(),
                        "key.pan_up".to_string(),
                        CommandInvocation::new(
                            "viewer.pan.by",
                            json!({ "dx": 0.0, "dy": 100.0, "canvas_size": [cw, ch] }),
                        ),
                    ),
                    NavKeyAction::Down if draw_h > ch + 2.0 => self.dispatch_view_only(
                        "win:1".to_string(),
                        "key.pan_down".to_string(),
                        CommandInvocation::new(
                            "viewer.pan.by",
                            json!({ "dx": 0.0, "dy": -100.0, "canvas_size": [cw, ch] }),
                        ),
                    ),
                    NavKeyAction::Up | NavKeyAction::PageUp => {
                        if let Some(index) = self.reading.step_dual_index(&self.snapshot, -1) {
                            self.dispatch_gui(
                                "win:1".to_string(),
                                "key.page_up".to_string(),
                                CommandInvocation::new("viewer.nav.select", json!({ "index": index })),
                            )
                        } else {
                            Task::none()
                        }
                    }
                    NavKeyAction::Down | NavKeyAction::PageDown => {
                        if let Some(index) = self.reading.step_dual_index(&self.snapshot, 1) {
                            self.dispatch_gui(
                                "win:1".to_string(),
                                "key.page_down".to_string(),
                                CommandInvocation::new("viewer.nav.select", json!({ "index": index })),
                            )
                        } else {
                            Task::none()
                        }
                    }
                    _ => Task::none(),
                }
            }
            photon_image_viewer_engine::ViewMode::Single => {
                let draw_h = self
                    .snapshot
                    .viewer
                    .image
                    .as_ref()
                    .map_or(0.0, |im| im.height as f32 * self.snapshot.viewer.effective_zoom(cw, ch));
                match nav {
                    NavKeyAction::Home if len > 0 => self.dispatch_gui(
                        "win:1".to_string(),
                        "key.home".to_string(),
                        CommandInvocation::new("viewer.nav.select", json!({ "index": 0 })),
                    ),
                    NavKeyAction::End if len > 0 => self.dispatch_gui(
                        "win:1".to_string(),
                        "key.end".to_string(),
                        CommandInvocation::new("viewer.nav.select", json!({ "index": len - 1 })),
                    ),
                    NavKeyAction::Up if draw_h > ch + 2.0 => self.dispatch_view_only(
                        "win:1".to_string(),
                        "key.pan_up".to_string(),
                        CommandInvocation::new(
                            "viewer.pan.by",
                            json!({ "dx": 0.0, "dy": 100.0, "canvas_size": [cw, ch] }),
                        ),
                    ),
                    NavKeyAction::Down if draw_h > ch + 2.0 => self.dispatch_view_only(
                        "win:1".to_string(),
                        "key.pan_down".to_string(),
                        CommandInvocation::new(
                            "viewer.pan.by",
                            json!({ "dx": 0.0, "dy": -100.0, "canvas_size": [cw, ch] }),
                        ),
                    ),
                    NavKeyAction::Up | NavKeyAction::PageUp => self.dispatch_gui(
                        "win:1".to_string(),
                        "key.page_up".to_string(),
                        CommandInvocation::new("viewer.nav.prev", json!({})),
                    ),
                    NavKeyAction::Down | NavKeyAction::PageDown => self.dispatch_gui(
                        "win:1".to_string(),
                        "key.page_down".to_string(),
                        CommandInvocation::new("viewer.nav.next", json!({})),
                    ),
                    _ => Task::none(),
                }
            }
        }
    }

    fn handle_scrollbar_seek(&mut self, ratio: f32) -> Task<UiMessage> {
        let [cw, ch] = self.canvas_size();
        let bounds = Size::new(cw, ch);
        let ratio = ratio.clamp(0.0, 1.0);
        match self.snapshot.viewer.view_mode {
            photon_image_viewer_engine::ViewMode::ManhwaScroll => {
                let next_idx = self.reading.set_manhwa_scroll_ratio(ratio, &self.snapshot, bounds);
                self.reading.sync_into_snapshot(&mut self.snapshot, bounds);
                if self.translate_overlay_open {
                    self.translate.sync_into_snapshot(&mut self.snapshot, &self.reading, bounds);
                }
                if let Some(index) = next_idx {
                    let cmd = CommandInvocation::new("viewer.nav.select", json!({ "index": index }));
                    return self.dispatch_gui("win:1".to_string(), "manhwa.scrollbar".to_string(), cmd);
                }
                Task::none()
            }
            photon_image_viewer_engine::ViewMode::DualSpread => {
                let draw_h = self.snapshot.reading.quads.iter().map(|q| q.rect.height).fold(0.0_f32, f32::max);
                if draw_h <= ch + 2.0 {
                    return Task::none();
                }
                let max_pan = (draw_h - ch) * 0.5;
                let target_pan_y = max_pan - ratio * (draw_h - ch);
                let dy = target_pan_y - self.snapshot.viewer.pan[1];
                let cmd =
                    CommandInvocation::new("viewer.pan.by", json!({ "dx": 0.0, "dy": dy, "canvas_size": [cw, ch] }));
                self.dispatch_view_only("win:1".to_string(), "dual.scrollbar".to_string(), cmd)
            }
            photon_image_viewer_engine::ViewMode::Single => {
                let Some(img) = &self.snapshot.viewer.image else {
                    return Task::none();
                };
                let draw_h = img.height as f32 * self.snapshot.viewer.effective_zoom(cw, ch);
                if draw_h <= ch + 2.0 {
                    return Task::none();
                }
                let max_pan = (draw_h - ch) * 0.5;
                let target_pan_y = max_pan - ratio * (draw_h - ch);
                let dy = target_pan_y - self.snapshot.viewer.pan[1];
                let cmd =
                    CommandInvocation::new("viewer.pan.by", json!({ "dx": 0.0, "dy": dy, "canvas_size": [cw, ch] }));
                self.dispatch_view_only("win:1".to_string(), "single.scrollbar".to_string(), cmd)
            }
        }
    }

    fn maybe_intercept_reading_command(&mut self, control_id: &str, command_id: &str) -> Option<Task<UiMessage>> {
        match self.snapshot.viewer.view_mode {
            photon_image_viewer_engine::ViewMode::DualSpread
                if matches!(command_id, "viewer.nav.next" | "viewer.nav.prev") =>
            {
                let delta = if command_id == "viewer.nav.next" { 1 } else { -1 };
                let index = self.reading.step_dual_index(&self.snapshot, delta)?;
                Some(self.dispatch_gui(
                    "win:1".to_string(),
                    control_id.to_string(),
                    CommandInvocation::new("viewer.nav.select", json!({ "index": index })),
                ))
            }
            photon_image_viewer_engine::ViewMode::ManhwaScroll
                if matches!(command_id, "viewer.zoom.in" | "viewer.zoom.out") =>
            {
                let [cw, ch] = self.canvas_size();
                let bounds = Size::new(cw, ch);
                let factor = if command_id == "viewer.zoom.in" { 1.15 } else { 1.0 / 1.15 };
                self.reading.zoom_manhwa(factor, &self.snapshot, bounds);
                self.reading.sync_into_snapshot(&mut self.snapshot, bounds);
                Some(Task::none())
            }
            _ => None,
        }
    }

    fn handle_view_mode_message(&mut self, msg: ViewModeMsg, locked: bool) -> Task<UiMessage> {
        if locked {
            return Task::none();
        }
        match msg {
            ViewModeMsg::TogglePopover => {
                let next = !self.view_mode_popover_open;
                self.dismiss_menus();
                self.view_mode_popover_open = next;
                self.snapshot.view_mode_popover_open = next;
                Task::none()
            }
            ViewModeMsg::ClosePopover => {
                self.view_mode_popover_open = false;
                self.snapshot.view_mode_popover_open = false;
                Task::none()
            }
            ViewModeMsg::SetMode(mode) => self.dispatch_gui(
                "win:1".to_string(),
                "view_mode.set".to_string(),
                CommandInvocation::new("viewer.viewMode.set", json!({ "mode": mode.as_str() })),
            ),
            ViewModeMsg::SetRtl(rtl) => self.dispatch_gui(
                "win:1".to_string(),
                "view_mode.rtl".to_string(),
                CommandInvocation::new("viewer.viewMode.options", json!({ "rtl": rtl })),
            ),
            ViewModeMsg::SetCoverSeparate(cover) => self.dispatch_gui(
                "win:1".to_string(),
                "view_mode.cover".to_string(),
                CommandInvocation::new("viewer.viewMode.options", json!({ "cover_separate": cover })),
            ),
            ViewModeMsg::SetPageGap(gap) => self.dispatch_gui(
                "win:1".to_string(),
                "view_mode.gap".to_string(),
                CommandInvocation::new("viewer.viewMode.options", json!({ "page_gap": gap })),
            ),
            ViewModeMsg::SetManhwaFit(fit) => self.dispatch_gui(
                "win:1".to_string(),
                "view_mode.fit".to_string(),
                CommandInvocation::new("viewer.viewMode.options", json!({ "manhwa_fit": fit.as_str() })),
            ),
        }
    }

    fn handle_toggle_widget_card(&mut self, id: String, locked: bool) -> Task<UiMessage> {
        if !locked && !self.snapshot.collapsed_cards.insert(id.clone()) {
            self.snapshot.collapsed_cards.remove(&id);
        }
        Task::none()
    }

    fn handle_toggle_extra_tools(&mut self, locked: bool) -> Task<UiMessage> {
        if locked {
            return Task::none();
        }
        self.dismiss_menus();
        self.sidebar_collapsed = false;
        self.snapshot.sidebar_collapsed = false;
        if self.translate_overlay_open {
            self.translate_overlay_open = false;
            self.snapshot.translate_overlay_open = false;
        }
        self.dispatch_gui(
            "win:1".to_string(),
            "viewer.extra_tools.toggle".to_string(),
            CommandInvocation::new("viewer.extraTools.toggle", json!({})),
        )
    }

    fn handle_toggle_translate_overlay(&mut self, locked: bool) -> Task<UiMessage> {
        if !locked && self.snapshot.ui.ocr_translate_enabled && self.snapshot.viewer.image.is_some() {
            self.dismiss_menus();
            self.sidebar_collapsed = false;
            self.snapshot.sidebar_collapsed = false;
            self.translate_overlay_open = !self.translate_overlay_open;
            self.snapshot.translate_overlay_open = self.translate_overlay_open;
            let mut close_extra_task = Task::none();
            if self.snapshot.viewer.extra_tools_open {
                close_extra_task = self.dispatch_gui(
                    "win:1".to_string(),
                    "viewer.extra_tools.toggle".to_string(),
                    CommandInvocation::new("viewer.extraTools.toggle", json!({})),
                );
            }
            let [cw, ch] = self.canvas_size();
            let bounds = Size::new(cw, ch);
            self.reading.sync_into_snapshot(&mut self.snapshot, bounds);
            if self.translate_overlay_open {
                let action = self.translate.on_open();
                self.translate.sync_into_snapshot(&mut self.snapshot, &self.reading, bounds);
                return Task::batch([close_extra_task, self.execute_translate_action(action)]);
            }
            self.translate.sync_into_snapshot(&mut self.snapshot, &self.reading, bounds);
            return close_extra_task;
        }
        Task::none()
    }

    fn handle_toggle_sidebar_collapse(&mut self, locked: bool) -> Task<UiMessage> {
        if locked || !self.is_right_dock_visible() {
            return Task::none();
        }
        self.dismiss_menus();
        self.sidebar_collapsed = !self.sidebar_collapsed;
        self.snapshot.sidebar_collapsed = self.sidebar_collapsed;
        let [cw, ch] = self.canvas_size();
        let bounds = Size::new(cw, ch);
        self.reading.sync_into_snapshot(&mut self.snapshot, bounds);
        if self.translate_overlay_open {
            self.translate.sync_into_snapshot(&mut self.snapshot, &self.reading, bounds);
        }
        Task::none()
    }

    fn handle_dock_select_extra_tool(&mut self, tool: ExtraToolKind, locked: bool) -> Task<UiMessage> {
        if locked
            || self.snapshot.viewer.view_mode != photon_image_viewer_engine::ViewMode::Single
            || self.snapshot.viewer.image.is_none()
        {
            return Task::none();
        }
        self.dismiss_menus();
        if !self.sidebar_collapsed
            && !self.translate_overlay_open
            && self.snapshot.viewer.extra_tools_open
            && self.snapshot.viewer.extra_tool == tool
        {
            return self.handle_toggle_sidebar_collapse(locked);
        }
        self.sidebar_collapsed = false;
        self.snapshot.sidebar_collapsed = false;
        self.translate_overlay_open = false;
        self.snapshot.translate_overlay_open = false;
        let mut tasks = Vec::new();
        if !self.snapshot.viewer.extra_tools_open {
            tasks.push(self.dispatch_gui(
                "win:1".to_string(),
                "dock.extra_tools.open".to_string(),
                CommandInvocation::new("viewer.extraTools.toggle", json!({})),
            ));
        }
        tasks.push(self.dispatch_gui(
            "win:1".to_string(),
            "dock.extra_tools.select".to_string(),
            CommandInvocation::new("viewer.extraTools.select", json!({ "tool": tool.as_str() })),
        ));
        Task::batch(tasks)
    }

    fn handle_dock_select_translate(&mut self, locked: bool) -> Task<UiMessage> {
        if locked || !self.snapshot.ui.ocr_translate_enabled || self.snapshot.viewer.image.is_none() {
            return Task::none();
        }
        self.dismiss_menus();
        if !self.sidebar_collapsed && self.translate_overlay_open {
            return self.handle_toggle_sidebar_collapse(locked);
        }
        self.sidebar_collapsed = false;
        self.snapshot.sidebar_collapsed = false;
        self.translate_overlay_open = true;
        self.snapshot.translate_overlay_open = true;
        let mut close_extra = Task::none();
        if self.snapshot.viewer.extra_tools_open {
            close_extra = self.dispatch_gui(
                "win:1".to_string(),
                "dock.translate.close_extra".to_string(),
                CommandInvocation::new("viewer.extraTools.toggle", json!({})),
            );
        }
        let [cw, ch] = self.canvas_size();
        let bounds = Size::new(cw, ch);
        self.reading.sync_into_snapshot(&mut self.snapshot, bounds);
        let action = self.translate.on_open();
        self.translate.sync_into_snapshot(&mut self.snapshot, &self.reading, bounds);
        Task::batch([close_extra, self.execute_translate_action(action)])
    }

    fn handle_translate_message(&mut self, msg: TranslateMsg, locked: bool) -> Task<UiMessage> {
        if locked || !self.snapshot.ui.ocr_translate_enabled {
            return Task::none();
        }
        if let TranslateMsg::DragMove(pt) = msg {
            self.canvas_pointer = Some(pt);
            self.snapshot.canvas_pointer = Some(pt);
        }
        let [cw, ch] = self.canvas_size();
        let bounds = Size::new(cw, ch);
        let action = self.translate.handle_message(msg, &self.snapshot, &self.reading, bounds);
        self.translate.sync_into_snapshot(&mut self.snapshot, &self.reading, bounds);
        self.execute_translate_action(action)
    }

    fn execute_translate_action(&mut self, action: TranslateAction) -> Task<UiMessage> {
        match action {
            TranslateAction::None => Task::none(),
            TranslateAction::WarmUp(runtime, engine) => {
                Task::perform(async move { run_warmup_ocr_task(runtime, engine) }, |res| {
                    UiMessage::Translate(TranslateMsg::WarmUpFinished(res))
                })
            }
            TranslateAction::DownloadModel(engine) => {
                Task::perform(async move { run_download_ocr_task(engine) }, |res| {
                    UiMessage::Translate(TranslateMsg::DownloadFinished(res))
                })
            }
            TranslateAction::RunOcr(runtime, req) => {
                Task::perform(async move { run_ocr_task(runtime, req) }, |(path, replace_all, outcome)| {
                    UiMessage::Translate(TranslateMsg::OcrFinished { path, replace_all, outcome })
                })
            }
        }
    }

    fn handle_color_adjust_message(&mut self, msg: snapshot::ColorAdjustMsg, locked: bool) -> Task<UiMessage> {
        if locked {
            return Task::none();
        }
        self.dismiss_menus();
        let action = self.color_adjust.handle_message(msg, &self.snapshot);
        self.execute_color_adjust_action(action)
    }

    fn execute_color_adjust_action(&mut self, action: ColorAdjustAction) -> Task<UiMessage> {
        match action {
            ColorAdjustAction::None => {
                self.color_adjust.sync_into_snapshot(&mut self.snapshot);
                Task::none()
            }
            ColorAdjustAction::Dispatch(ctrl, cmd) => self.dispatch_gui("win:1".to_string(), ctrl, cmd),
            ColorAdjustAction::OpenSaveCopyDialog { suggested_path, format } => {
                if let Some(id) = self.system_dialogs.begin(SystemDialogKind::SaveFile) {
                    self.color_adjust.pending_save_copy = true;
                    let spec = SystemDialogSpec::viewer_export(&suggested_path, &format);
                    return Task::perform(run_save_file_async(id, spec), UiMessage::FilePicked);
                }
                Task::none()
            }
        }
    }

    fn execute_ai_tool_action(&mut self, action: AiToolAction) -> Task<UiMessage> {
        match action {
            AiToolAction::None => {
                self.ai_tools.sync_into_snapshot(&mut self.snapshot);
                Task::none()
            }
            AiToolAction::Dispatch(ctrl, cmd) => self.dispatch_gui("win:1".to_string(), ctrl, cmd),
            AiToolAction::OpenSaveCopyDialog { suggested_path, format, target } => {
                if let Some(id) = self.system_dialogs.begin(SystemDialogKind::SaveFile) {
                    self.ai_tools.pending_save_target = Some(target);
                    let spec = SystemDialogSpec::viewer_export(&suggested_path, &format);
                    return Task::perform(run_save_file_async(id, spec), UiMessage::FilePicked);
                }
                Task::none()
            }
            AiToolAction::DownloadOnnxModel(model) => {
                self.ai_tools.sync_into_snapshot(&mut self.snapshot);
                Task::perform(async move { download_onnx_model(model).map(|_| ()).map_err(|e| e.to_string()) }, |res| {
                    UiMessage::BgRemove(BgRemoveMsg::ModelDownloadFinished(res))
                })
            }
            AiToolAction::DownloadLamaModel => {
                self.ai_tools.sync_into_snapshot(&mut self.snapshot);
                Task::perform(async move { download_lama_model().map(|_| ()).map_err(|e| e.to_string()) }, |res| {
                    UiMessage::Watermark(WatermarkMsg::LamaDownloadFinished(res))
                })
            }
        }
    }

    fn copy_active_image_to_clipboard(&self) {
        let Some(img) = &self.snapshot.viewer.image else {
            return;
        };
        let (w, h, rgba_arc) = if let Some(lvl0) = img.pyramid.as_ref().and_then(|pyr| pyr.first()) {
            (lvl0.width, lvl0.height, Arc::clone(&lvl0.rgba8))
        } else {
            (img.overview_width, img.overview_height, Arc::clone(&img.rgba8))
        };
        if w == 0 || h == 0 {
            return;
        }
        let clipboard = self.system_clipboard.clone();
        let extra_open = self.snapshot.viewer.extra_tools_open && !self.snapshot.compare_original;
        let extra_tool = self.snapshot.viewer.extra_tool;
        let bg_state = self.snapshot.bg_remove.clone();
        let bg_model_ready = self.snapshot.bg_model_downloaded;
        let wm_state = self.snapshot.watermark.clone();
        let gemini_state = self.snapshot.gemini.clone();
        let quick_edit = self.snapshot.quick_edit.clone();
        let rotation_turns = ((self.snapshot.viewer.rotation_deg.round() as i32).rem_euclid(360) / 90) as u8;

        let _ = std::thread::Builder::new().name("koga-copy-image".to_string()).spawn(move || {
            let (out_w, out_h, mut out_rgba) = if extra_open {
                match extra_tool {
                    ExtraToolKind::AiBackgroundRemover
                        if bg_state.enabled
                            && !bg_state.preview_baked
                            && (bg_state.engine != BgEngineKind::Onnx || bg_model_ready) =>
                    {
                        let mut params = bg_state.to_params();
                        params.preview_mode = BgPreviewMode::Composite;
                        match remove_background_rgba(w, h, rgba_arc.as_ref().clone(), &params) {
                            Ok(px) => (w, h, px),
                            Err(_) => (w, h, rgba_arc.as_ref().clone()),
                        }
                    }
                    ExtraToolKind::AiWatermarkRemover
                        if wm_state.enabled && !wm_state.preview_baked && !wm_state.regions.is_empty() =>
                    {
                        match remove_watermarks_rgba(w, h, rgba_arc.as_ref().clone(), &wm_state.to_params()) {
                            Ok(px) => (w, h, px),
                            Err(_) => (w, h, rgba_arc.as_ref().clone()),
                        }
                    }
                    ExtraToolKind::GeminiLogoRemover if gemini_state.enabled && !gemini_state.preview_baked => {
                        match remove_gemini_watermark_rgba(w, h, rgba_arc.as_ref().clone(), &gemini_state.to_params()) {
                            Ok(px) => (w, h, px),
                            Err(_) => (w, h, rgba_arc.as_ref().clone()),
                        }
                    }
                    ExtraToolKind::Transform | ExtraToolKind::Crop | ExtraToolKind::Resize
                        if quick_edit.is_dirty(w, h) =>
                    {
                        match apply_quick_edit_rgba(w, h, rgba_arc.as_ref().clone(), &quick_edit.to_pipeline()) {
                            Ok((ew, eh, px)) => (ew, eh, px),
                            Err(_) => (w, h, rgba_arc.as_ref().clone()),
                        }
                    }
                    _ => apply_view_rotation(w, h, &rgba_arc, rotation_turns),
                }
            } else {
                apply_view_rotation(w, h, &rgba_arc, rotation_turns)
            };
            sanitize_straight_rgba8(&mut out_rgba);
            clipboard.write_rgba8(out_w, out_h, Arc::new(out_rgba));
        });
    }

    fn handle_canvas_drag_start(&mut self, locked: bool) -> Task<UiMessage> {
        if locked {
            return Task::none();
        }
        self.dismiss_menus();
        let canvas = self.canvas_size();
        if let Some(pos) = self.canvas_pointer {
            if self.quick_edit.try_begin_crop_drag(pos, &self.snapshot, canvas) {
                self.dragging = false;
                self.quick_edit.sync_into_snapshot(&mut self.snapshot);
                return Task::none();
            }
            if self.quick_edit.try_begin_gemini_drag(pos, &self.snapshot, canvas) {
                self.dragging = false;
                self.quick_edit.sync_into_snapshot(&mut self.snapshot);
                return Task::none();
            }
            if self.ai_tools.try_begin_wm_drag(pos, &self.snapshot, canvas) {
                self.dragging = false;
                self.ai_tools.sync_into_snapshot(&mut self.snapshot);
                return Task::none();
            }
        }
        self.dragging = self.snapshot.viewer.image.is_some();
        self.drag_cursor = None;
        Task::none()
    }

    fn handle_canvas_drag_end(&mut self) -> Task<UiMessage> {
        self.dragging = false;
        self.drag_cursor = None;
        if let Some(cmd) = self.quick_edit.finish_crop_drag() {
            return self.dispatch_gui("win:1".to_string(), "edit.crop.drag".to_string(), cmd);
        }
        if let Some(cmd) = self.quick_edit.finish_gemini_drag() {
            return self.dispatch_gui("win:1".to_string(), "gemini.region.drag".to_string(), cmd);
        }
        if let Some(cmd) = self.ai_tools.finish_wm_drag() {
            return self.dispatch_gui("win:1".to_string(), "wm.region.drag".to_string(), cmd);
        }
        Task::none()
    }

    fn handle_canvas_pointer_move(&mut self, pos: Point, locked: bool) -> Task<UiMessage> {
        if !locked {
            self.canvas_pointer = Some(pos);
            self.snapshot.canvas_pointer = Some(pos);
            let canvas = self.canvas_size();
            if self.quick_edit.is_crop_dragging() {
                if self.quick_edit.update_crop_drag(pos, &self.snapshot, canvas) {
                    self.quick_edit.sync_into_snapshot(&mut self.snapshot);
                }
            } else if self.quick_edit.is_gemini_dragging() {
                if self.quick_edit.update_gemini_drag(pos, &self.snapshot, canvas) {
                    self.quick_edit.sync_into_snapshot(&mut self.snapshot);
                }
            } else if self.ai_tools.is_wm_dragging() {
                if self.ai_tools.update_wm_drag(pos, &self.snapshot, canvas) {
                    self.ai_tools.sync_into_snapshot(&mut self.snapshot);
                }
            } else {
                self.quick_edit.on_canvas_hover(pos, &self.snapshot, canvas);
                self.ai_tools.on_canvas_hover(pos, &self.snapshot, canvas);
                self.snapshot.crop_hover_handle = self
                    .quick_edit
                    .crop_hover_handle
                    .or(self.quick_edit.gemini_hover_handle)
                    .or(self.ai_tools.wm_hover_handle);
            }
        }
        Task::none()
    }

    fn handle_file_picked(&mut self, res: photon_image_viewer_system_dialog::SystemDialogResult) -> Task<UiMessage> {
        if !self.system_dialogs.complete(res.id) {
            return Task::none();
        }
        match res.kind {
            SystemDialogKind::SaveFile => {
                if let Some(target) = self.ai_tools.pending_save_target.take() {
                    if let Some(path) = res.path {
                        let (ctrl, cmd_id) = match target {
                            AiSaveTarget::BgRemove => ("bg.save_copy", "viewer.bg.save"),
                            AiSaveTarget::Watermark => ("wm.save_copy", "viewer.watermark.save"),
                        };
                        let cmd = CommandInvocation::new(cmd_id, json!({ "path": path.to_string_lossy() }));
                        return self.dispatch_gui("win:1".to_string(), ctrl.to_string(), cmd);
                    }
                    return Task::none();
                }
                if self.color_adjust.pending_save_copy {
                    self.color_adjust.pending_save_copy = false;
                    if let Some(path) = res.path {
                        let cmd = CommandInvocation::new(
                            "viewer.colorAdjust.saveCopy",
                            json!({ "path": path.to_string_lossy() }),
                        );
                        return self.dispatch_gui("win:1".to_string(), "color_adjust.save_copy".to_string(), cmd);
                    }
                    return Task::none();
                }
                if self.denoise.pending_save_copy {
                    self.denoise.pending_save_copy = false;
                    if let Some(path) = res.path {
                        let cmd =
                            CommandInvocation::new("viewer.denoise.save", json!({ "path": path.to_string_lossy() }));
                        return self.dispatch_gui("win:1".to_string(), "denoise.save_copy".to_string(), cmd);
                    }
                    return Task::none();
                }
                if self.quick_edit.pending_gemini_save_copy {
                    self.quick_edit.pending_gemini_save_copy = false;
                    if let Some(path) = res.path {
                        let cmd =
                            CommandInvocation::new("viewer.gemini.save", json!({ "path": path.to_string_lossy() }));
                        return self.dispatch_gui("win:1".to_string(), "gemini.save_copy".to_string(), cmd);
                    }
                    return Task::none();
                }
                if self.quick_edit.pending_save_copy {
                    self.quick_edit.pending_save_copy = false;
                    if let Some(path) = res.path {
                        let cmd = CommandInvocation::new("viewer.edit.save", json!({ "path": path.to_string_lossy() }));
                        return self.dispatch_gui("win:1".to_string(), "edit.save_copy".to_string(), cmd);
                    }
                    return Task::none();
                }
                if let Some((dialog_id, field)) = self.pending_save_field.take()
                    && let Some(path) = res.path
                {
                    let cmd = CommandInvocation::new(
                        "ui.dialog.setField",
                        json!({ "dialog_id": dialog_id, "field": field, "value": path.to_string_lossy() }),
                    );
                    return self.dispatch_gui("win:1".to_string(), format!("dialog:{dialog_id}.browse.{field}"), cmd);
                }
                Task::none()
            }
            SystemDialogKind::OpenFile | SystemDialogKind::PickFolder => {
                if let Some((dialog_id, field)) = self.pending_open_field.take() {
                    if let Some(path) = res.path {
                        let cmd = CommandInvocation::new(
                            "ui.dialog.setField",
                            json!({ "dialog_id": dialog_id, "field": field, "value": path.to_string_lossy() }),
                        );
                        return self.dispatch_gui(
                            "win:1".to_string(),
                            format!("dialog:{dialog_id}.browse.{field}"),
                            cmd,
                        );
                    }
                    return Task::none();
                }
                if let Some(path) = res.path {
                    let cmd = CommandInvocation::new("viewer.openFile", json!({ "path": path }));
                    return self.dispatch_gui("win:1".to_string(), "file_picker".to_string(), cmd);
                }
                Task::none()
            }
        }
    }

    fn frame_inset(&self) -> f32 {
        if self.chrome.custom_titlebar && !self.snapshot.viewer.fullscreen && !self.maximized {
            WindowChromeMetrics::standard().shadow_margin
        } else {
            0.0
        }
    }

    fn is_translate_sidebar_open(&self) -> bool {
        self.translate_overlay_open && self.snapshot.ui.ocr_translate_enabled
    }

    fn is_right_dock_visible(&self) -> bool {
        self.snapshot.viewer.extra_tools_open || self.is_translate_sidebar_open()
    }

    fn effective_panel_width(&self) -> f32 {
        if !self.is_right_dock_visible() || self.sidebar_collapsed {
            return 0.0;
        }
        let content_w = (self.window_size.width - self.frame_inset() * 2.0 - kit::RIGHT_DOCK_RAIL_WIDTH).max(320.0);
        let max_w = (content_w * 0.50).max(MIN_SIDEBAR_WIDTH);
        self.sidebar_width.clamp(MIN_SIDEBAR_WIDTH, max_w)
    }

    fn effective_sidebar_width(&self) -> f32 {
        if !self.is_right_dock_visible() {
            return 0.0;
        }
        self.effective_panel_width() + kit::RIGHT_DOCK_RAIL_WIDTH
    }

    fn dismiss_menus(&mut self) {
        self.context_menu = None;
        self.snapshot.context_menu = None;
        self.app_menu_open = false;
        self.snapshot.app_menu_open = false;
        self.view_mode_popover_open = false;
        self.snapshot.view_mode_popover_open = false;
    }

    fn is_overlay_auto_hide(&self) -> bool {
        self.snapshot.ui.auto_hide_toolbar && self.snapshot.viewer.image.is_some()
    }

    fn is_top_bar_visible(&self) -> bool {
        !self.is_overlay_auto_hide()
            || self.top_bar_hovered
            || self.context_menu.is_some()
            || self.app_menu_open
            || self.view_mode_popover_open
    }

    fn is_bottom_bar_visible(&self) -> bool {
        !self.is_overlay_auto_hide() || self.bottom_bar_hovered || self.context_menu.is_some() || self.app_menu_open
    }

    fn view(&self, native_id: window::Id) -> Element<'_, UiMessage> {
        let tokens = ThemeTokens::from_appearance(self.snapshot.ui.theme, self.snapshot.ui.appearance);
        let logical_id = 1;
        let inset = self.frame_inset();
        let rounded_csd = self.chrome.custom_titlebar && !self.snapshot.viewer.fullscreen && !self.maximized;
        let bottom_radius = if rounded_csd { WindowChromeMetrics::standard().corner_radius } else { 0.0 };
        let content_window_size = Size::new(
            (self.window_size.width - inset * 2.0).max(100.0),
            (self.window_size.height - inset * 2.0).max(100.0),
        );

        let canvas_base: Element<'_, UiMessage> = if self.is_translate_sidebar_open() && !self.snapshot.is_ui_locked() {
            components::translate_overlay::canvas_overlay(
                tokens,
                components::canvas_view::view(tokens, &self.snapshot, logical_id),
                &self.snapshot,
            )
        } else {
            components::canvas_view::view(tokens, &self.snapshot, logical_id)
        };

        let canvas_area: Element<'_, UiMessage> = if self.is_right_dock_visible() {
            let dock = components::right_dock::view(tokens, &self.snapshot);
            if self.sidebar_collapsed {
                row![canvas_base, dock].width(Length::Fill).height(Length::Fill).into()
            } else {
                let pw = self.effective_panel_width();
                let panel = if self.is_translate_sidebar_open() {
                    components::translate_overlay::sidebar_view(tokens, &self.snapshot, pw)
                } else {
                    components::extra_tools_sidebar::view(tokens, &self.snapshot, pw)
                };
                row![canvas_base, panel, dock].width(Length::Fill).height(Length::Fill).into()
            }
        } else {
            canvas_base
        };

        let toolbar_bottom_radius = if self.snapshot.ui.show_status_bar { 0.0 } else { bottom_radius };
        let mut main_layout = column![].width(Length::Fill).height(Length::Fill);

        if self.is_overlay_auto_hide() {
            let mut overlay_col = column![].width(Length::Fill).height(Length::Fill);
            if self.is_top_bar_visible() {
                overlay_col = overlay_col
                    .push(components::top_toolbar::view(
                        tokens,
                        &self.chrome,
                        self.maximized,
                        self.app_icon.clone(),
                        native_id,
                        &self.snapshot,
                    ))
                    .push(kit::divider(tokens));
            }
            overlay_col = overlay_col.push(space::vertical());
            if self.is_bottom_bar_visible() {
                overlay_col = overlay_col.push(kit::divider(tokens)).push(components::bottom_toolbar::view(
                    tokens,
                    &self.snapshot,
                    logical_id,
                    toolbar_bottom_radius,
                ));
            }
            main_layout = main_layout.push(stack![canvas_area, overlay_col].width(Length::Fill).height(Length::Fill));
            if let Some(notice) = self.snapshot.ui.notices.last() {
                main_layout = main_layout.push(kit::divider(tokens)).push(kit::notice_banner(
                    tokens,
                    &notice.message,
                    !self.snapshot.is_ui_locked(),
                    UiMessage::DismissNotices { window_id: logical_id },
                ));
            }
        } else {
            main_layout = main_layout
                .push(components::top_toolbar::view(
                    tokens,
                    &self.chrome,
                    self.maximized,
                    self.app_icon.clone(),
                    native_id,
                    &self.snapshot,
                ))
                .push(kit::divider(tokens))
                .push(canvas_area);

            if let Some(notice) = self.snapshot.ui.notices.last() {
                main_layout = main_layout.push(kit::divider(tokens)).push(kit::notice_banner(
                    tokens,
                    &notice.message,
                    !self.snapshot.is_ui_locked(),
                    UiMessage::DismissNotices { window_id: logical_id },
                ));
            }
            main_layout = main_layout.push(kit::divider(tokens)).push(components::bottom_toolbar::view(
                tokens,
                &self.snapshot,
                logical_id,
                toolbar_bottom_radius,
            ));
        }

        if self.snapshot.ui.show_status_bar {
            main_layout = main_layout.push(kit::divider(tokens)).push(components::status_bar::view(
                tokens,
                &self.snapshot,
                bottom_radius,
            ));
        }

        let content: Element<'_, UiMessage> = if let Some(dialog) =
            components::dialog_host::view(tokens, &self.snapshot, logical_id, content_window_size)
        {
            let pref_w = self.snapshot.ui.dialogs.last().and_then(|d| d.preferred_width);
            kit::modal_overlay_with_preferred_width(
                tokens,
                main_layout.into(),
                dialog,
                self.snapshot.dialog_pos,
                self.snapshot.dialog_size,
                pref_w,
                content_window_size,
            )
        } else {
            let base: Element<'_, UiMessage> = if self.snapshot.app_menu_open {
                let entries = build_app_menu(&self.snapshot.ui, self.snapshot.viewer.image.is_some());
                let menu_w =
                    compute_context_entries_width(&entries, tokens.raw.font_size_md, content_window_size.width);
                let right_inset = unified_header_right_inset(&self.chrome, self.snapshot.viewer.fullscreen);
                let anchor = Point::new(
                    (content_window_size.width - right_inset - menu_w).max(4.0),
                    WindowChromeMetrics::standard().total_top_inset() + 3.0,
                );
                kit::context_menu_overlay(
                    tokens,
                    main_layout.into(),
                    anchor,
                    content_window_size,
                    &entries,
                    logical_id,
                    UiMessage::Kit,
                )
            } else if let Some(anchor) = self.snapshot.context_menu {
                let entries = build_canvas_context_menu(
                    &self.snapshot.ui,
                    self.snapshot.viewer.image.is_some(),
                    self.snapshot.viewer.playlist.len() > 1,
                );
                kit::context_menu_overlay(
                    tokens,
                    main_layout.into(),
                    anchor,
                    content_window_size,
                    &entries,
                    logical_id,
                    UiMessage::Kit,
                )
            } else if self.view_mode_popover_open {
                let right_inset = unified_header_right_inset(&self.chrome, self.snapshot.viewer.fullscreen);
                components::view_mode_popover::overlay(
                    tokens,
                    main_layout.into(),
                    &self.snapshot,
                    content_window_size,
                    right_inset,
                )
            } else {
                main_layout.into()
            };
            if self.system_dialogs.is_open() {
                let lock_shield: Element<'_, UiMessage> = opaque(
                    mouse_area(
                        container(space())
                            .width(Length::Fill)
                            .height(Length::Fill)
                            .style(move |_| tokens.backdrop_style()),
                    )
                    .on_press(UiMessage::Kit(KitEvent::CloseContextMenu))
                    .on_right_press(UiMessage::Kit(KitEvent::CloseContextMenu)),
                );
                stack![base, lock_shield].width(Length::Fill).height(Length::Fill).into()
            } else {
                base
            }
        };

        if self.chrome.custom_titlebar && !self.snapshot.viewer.fullscreen {
            wrap_with_window_frame(
                tokens,
                &self.chrome,
                self.snapshot.viewer.fullscreen,
                self.maximized,
                content,
                move |ev| UiMessage::WindowChrome(native_id, ev),
            )
        } else {
            kit::themed_shell(tokens, content)
        }
    }

    fn canvas_size(&self) -> [f32; 2] {
        let inset = self.frame_inset();
        let sidebar_w = self.effective_sidebar_width();
        let filmstrip_h = if self.snapshot.viewer.filmstrip { 81.0 } else { 0.0 };
        let docked_bars_h =
            if self.is_overlay_auto_hide() { 0.0 } else { 55.0 + WindowChromeMetrics::standard().total_top_inset() };
        let chrome_h = filmstrip_h + docked_bars_h + inset * 2.0;
        [(self.window_size.width - inset * 2.0 - sidebar_w).max(100.0), (self.window_size.height - chrome_h).max(100.0)]
    }

    fn handle_scroll(&mut self, delta: mouse::ScrollDelta) -> Task<UiMessage> {
        let wheel_delta = match delta {
            mouse::ScrollDelta::Lines { y, .. } => y * 50.0,
            mouse::ScrollDelta::Pixels { y, .. } => y,
        };
        if wheel_delta.abs() < f32::EPSILON {
            return Task::none();
        }
        let canvas_size = self.canvas_size();
        if self.snapshot.viewer.view_mode == photon_image_viewer_engine::ViewMode::ManhwaScroll {
            let bounds = Size::new(canvas_size[0], canvas_size[1]);
            let next_idx = self.reading.scroll_manhwa(-wheel_delta * 2.2, &self.snapshot, bounds);
            self.reading.sync_into_snapshot(&mut self.snapshot, bounds);
            if self.translate_overlay_open {
                self.translate.sync_into_snapshot(&mut self.snapshot, &self.reading, bounds);
            }
            if let Some(index) = next_idx {
                let cmd = CommandInvocation::new("viewer.nav.select", json!({ "index": index }));
                return self.dispatch_gui("win:1".to_string(), "manhwa.scroll".to_string(), cmd);
            }
            return Task::none();
        }
        let params = if let Some(pos) = self.canvas_pointer {
            json!({ "delta": wheel_delta, "canvas_size": canvas_size, "anchor": [pos.x, pos.y] })
        } else {
            json!({ "delta": wheel_delta, "canvas_size": canvas_size })
        };
        let cmd = CommandInvocation::new("viewer.zoom.step", params);
        self.dispatch_view_only("win:1".to_string(), "canvas.scroll".to_string(), cmd)
    }

    fn handle_global_pointer_move(&mut self, pos: Point) -> Task<UiMessage> {
        if self.sidebar_resizing {
            if let Some(prev) = self.sidebar_resize_cursor.replace(pos) {
                let content_w = (self.window_size.width - self.frame_inset() * 2.0).max(320.0);
                let max_w = (content_w * 0.50).max(MIN_SIDEBAR_WIDTH);
                let dx = prev.x - pos.x;
                self.sidebar_width = (self.sidebar_width + dx).clamp(MIN_SIDEBAR_WIDTH, max_w);
                if self.is_translate_sidebar_open() {
                    let [cw, ch] = self.canvas_size();
                    let bounds = Size::new(cw, ch);
                    self.reading.sync_into_snapshot(&mut self.snapshot, bounds);
                    self.translate.sync_into_snapshot(&mut self.snapshot, &self.reading, bounds);
                }
            }
            return Task::none();
        }
        let avail = [self.window_size.width.max(200.0), self.window_size.height.max(160.0)];
        if self.dialog_resizing {
            if let Some(prev) = self.dialog_resize_cursor.replace(pos) {
                let m = DialogMetrics::from_tokens(
                    &ThemeTokens::from_appearance(self.snapshot.ui.theme, self.snapshot.ui.appearance).raw,
                );
                let [cur_w, cur_h] = self.dialog_size.unwrap_or([m.card_width.min(avail[0] - 24.0), 320.0]);
                let anchor = self.dialog_pos.unwrap_or_else(|| m.initial_top_left(avail, [cur_w, cur_h]));
                let max_from_pos = [(avail[0] - anchor[0] - 12.0).max(160.0), (avail[1] - anchor[1] - 12.0).max(120.0)];
                let [next_w, next_h] = m.clamp_size(
                    [max_from_pos[0] + 24.0, max_from_pos[1] + 24.0],
                    [cur_w + pos.x - prev.x, cur_h + pos.y - prev.y],
                );
                self.dialog_pos = Some(anchor);
                self.dialog_size = Some([next_w, next_h]);
                self.snapshot.dialog_pos = self.dialog_pos;
                self.snapshot.dialog_size = self.dialog_size;
            }
            return Task::none();
        }
        if self.dialog_dragging {
            if let Some(prev) = self.dialog_drag_cursor.replace(pos) {
                let m = DialogMetrics::from_tokens(
                    &ThemeTokens::from_appearance(self.snapshot.ui.theme, self.snapshot.ui.appearance).raw,
                );
                let [cap_w, cap_h] = m.max_viewport_size(avail);
                let card_w = self.dialog_size.map_or(m.card_width.min(cap_w), |s| s[0]);
                let card_h = self.dialog_size.map_or(m.min_height.min(cap_h), |s| s[1]);
                let cur = self.dialog_pos.unwrap_or_else(|| m.initial_top_left(avail, [card_w, cap_h.min(440.0)]));
                self.dialog_pos =
                    Some(m.clamp_top_left(avail, [card_w, card_h], [cur[0] + pos.x - prev.x, cur[1] + pos.y - prev.y]));
                self.snapshot.dialog_pos = self.dialog_pos;
            }
            return Task::none();
        }
        if !self.dragging {
            return Task::none();
        }
        let Some(prev) = self.drag_cursor.replace(pos) else {
            return Task::none();
        };
        let dx = pos.x - prev.x;
        let dy = pos.y - prev.y;
        if dx.abs() < f32::EPSILON && dy.abs() < f32::EPSILON {
            return Task::none();
        }
        if self.snapshot.viewer.view_mode == photon_image_viewer_engine::ViewMode::ManhwaScroll {
            let [cw, ch] = self.canvas_size();
            let bounds = Size::new(cw, ch);
            self.reading.pan_manhwa_x(dx, &self.snapshot, bounds);
            let next_idx = self.reading.scroll_manhwa(-dy, &self.snapshot, bounds);
            self.reading.sync_into_snapshot(&mut self.snapshot, bounds);
            if self.translate_overlay_open {
                self.translate.sync_into_snapshot(&mut self.snapshot, &self.reading, bounds);
            }
            if let Some(index) = next_idx {
                let cmd = CommandInvocation::new("viewer.nav.select", json!({ "index": index }));
                return self.dispatch_gui("win:1".to_string(), "manhwa.drag".to_string(), cmd);
            }
            return Task::none();
        }
        let cmd =
            CommandInvocation::new("viewer.pan.by", json!({ "dx": dx, "dy": dy, "canvas_size": self.canvas_size() }));
        self.dispatch_view_only("win:1".to_string(), "canvas.drag".to_string(), cmd)
    }

    fn start_control_server(&mut self, tx: iced::futures::channel::mpsc::Sender<u64>) -> Task<UiMessage> {
        if self.control_server.is_some() {
            return Task::none();
        }
        self.rpc_tx = Some(tx.clone());
        if let Ok(mut slot) = self.wake_tx_slot.lock() {
            *slot = Some(tx.clone());
        }

        if let Ok(server) = LiveControlServer::start(
            self.control_port,
            Arc::clone(&self.session),
            Arc::new(move |rev| {
                let mut sender = tx.clone();
                let _ = sender.try_send(rev);
            }),
        ) {
            eprintln!("[photon-image-viewer] control server listening at {}", server.addr());
            self.control_server = Some(server);
        }
        self.sync_from_engine()
    }

    fn dispatch_gui(&mut self, window_id: String, control_id: String, cmd: CommandInvocation) -> Task<UiMessage> {
        if let Ok(mut guard) = self.session.lock() {
            let _ = guard.execute_from(CommandSource::Gui { window_id, control_id }, cmd);
        }
        self.sync_from_engine()
    }

    fn dispatch_view_only(&mut self, window_id: String, control_id: String, cmd: CommandInvocation) -> Task<UiMessage> {
        if let Ok(mut guard) = self.session.lock() {
            let _ = guard.execute_from(CommandSource::Gui { window_id, control_id }, cmd);
            self.snapshot.revision = guard.revision();
            if let Ok(viewer) = guard.slot::<photon_image_viewer_engine::ViewerState>() {
                self.snapshot.viewer.zoom = viewer.zoom;
                self.snapshot.viewer.fit_mode = viewer.fit_mode;
                self.snapshot.viewer.pan = viewer.pan;
                self.snapshot.viewer.last_canvas_size = viewer.last_canvas_size;
            }
        }
        self.update_visible_tiles();
        self.snapshot.tile_handles = self.tile_handles.clone();
        if self.snapshot.viewer.view_mode != photon_image_viewer_engine::ViewMode::Single {
            let [cw, ch] = self.canvas_size();
            self.reading.sync_into_snapshot(&mut self.snapshot, Size::new(cw, ch));
        }
        if self.translate_overlay_open {
            let [cw, ch] = self.canvas_size();
            self.translate.sync_into_snapshot(&mut self.snapshot, &self.reading, Size::new(cw, ch));
        }
        Task::none()
    }

    fn sync_from_engine(&mut self) -> Task<UiMessage> {
        let prev_handle = self
            .snapshot
            .viewer
            .image
            .as_ref()
            .zip(self.snapshot.image_handle.clone())
            .map(|(img, h)| (img.generation, h));

        if let Ok(guard) = self.session.lock() {
            let next_dialog_id =
                guard.slot::<photon_image_viewer_engine::UiState>().ok().and_then(|ui| ui.dialogs.last()).map(|d| d.id);
            if next_dialog_id.is_some() {
                self.dragging = false;
                self.drag_cursor = None;
                self.context_menu = None;
                self.app_menu_open = false;
            }
            if next_dialog_id != self.last_dialog_id {
                self.last_dialog_id = next_dialog_id;
                self.dialog_dragging = false;
                self.dialog_drag_cursor = None;
                self.dialog_resizing = false;
                self.dialog_resize_cursor = None;
                self.dialog_size = None;
                let pref_w = guard
                    .slot::<photon_image_viewer_engine::UiState>()
                    .ok()
                    .and_then(|ui| ui.dialogs.last())
                    .and_then(|d| d.preferred_width);
                self.dialog_pos = next_dialog_id.map(|_| {
                    let m = DialogMetrics::from_tokens(
                        &ThemeTokens::from_appearance(self.snapshot.ui.theme, self.snapshot.ui.appearance).raw,
                    );
                    let avail = [self.window_size.width.max(200.0), self.window_size.height.max(160.0)];
                    let [_, cap_h] = m.max_viewport_size(avail);
                    let card_w = m.effective_card_width(avail, pref_w);
                    m.initial_top_left(avail, [card_w, cap_h.min(440.0)])
                });
            }
            let prev_collapsed = std::mem::take(&mut self.snapshot.collapsed_cards);
            self.snapshot = UiSnapshot::from_session(
                &guard,
                prev_handle,
                BTreeMap::new(),
                &self.thumb_handles,
                self.canvas_pointer,
                self.dialog_pos,
                self.dialog_size,
            );
            self.snapshot.collapsed_cards = prev_collapsed;
            self.snapshot.context_menu = self.context_menu;
            self.snapshot.app_menu_open = self.app_menu_open;
        }
        self.sync_local_thumbnails();
        self.quick_edit.sync_into_snapshot(&mut self.snapshot);
        self.denoise.sync_into_snapshot(&mut self.snapshot);
        self.color_adjust.sync_into_snapshot(&mut self.snapshot);
        self.ai_tools.sync_into_snapshot(&mut self.snapshot);
        let [cw, ch] = self.canvas_size();
        let bounds = Size::new(cw, ch);
        self.reading.sync_into_snapshot(&mut self.snapshot, bounds);
        self.snapshot.view_mode_popover_open = self.view_mode_popover_open;
        if !self.snapshot.ui.ocr_translate_enabled {
            self.translate_overlay_open = false;
        }
        self.snapshot.translate_overlay_open = self.translate_overlay_open;
        if !self.is_right_dock_visible() {
            self.sidebar_collapsed = false;
        }
        self.snapshot.sidebar_collapsed = self.sidebar_collapsed;
        self.translate.check_idle_unload(self.snapshot.ai_auto_unload_secs);
        self.translate.sync_into_snapshot(&mut self.snapshot, &self.reading, bounds);
        if self.decode_ms.is_none() && self.snapshot.viewer.load_status == LoadStatus::Ready {
            self.decode_ms = Some(self.start_time.elapsed().as_secs_f64() * 1000.0);
        }
        self.update_visible_tiles();
        self.snapshot.tile_handles = self.tile_handles.clone();

        let mut tasks = vec![self.reconcile_windows()];
        if self.snapshot.viewer.open_request_seq != self.last_open_request_seq {
            self.last_open_request_seq = self.snapshot.viewer.open_request_seq;
            self.dismiss_menus();
            if let Some(id) = self.system_dialogs.begin(SystemDialogKind::OpenFile) {
                tasks.push(Task::perform(
                    run_open_file_async(id, SystemDialogSpec::viewer_open()),
                    UiMessage::FilePicked,
                ));
            }
        }
        if self.snapshot.viewer.open_with_request_seq != self.last_open_with_request_seq {
            self.last_open_with_request_seq = self.snapshot.viewer.open_with_request_seq;
            self.dismiss_menus();
            if let Some(img) = &self.snapshot.viewer.image {
                tasks.push(Task::perform(run_open_with_async(img.path.clone()), UiMessage::OpenWithDone));
            }
        }
        if self.snapshot.viewer.fullscreen != self.last_fullscreen {
            self.last_fullscreen = self.snapshot.viewer.fullscreen;
            let mode = if self.last_fullscreen { window::Mode::Fullscreen } else { window::Mode::Windowed };
            for &nid in self.windows.keys() {
                tasks.push(window::set_mode(nid, mode));
            }
        }
        if let Some(req) = self.snapshot.ui.pending_screenshot.clone()
            && self.active_screenshot_id != Some(req.id)
        {
            self.active_screenshot_id = Some(req.id);
            tasks.push(capture_window_screenshot_task(req, UiMessage::DebugScreenshotDone));
        }
        Task::batch(tasks)
    }

    fn finish_debug_screenshot(&mut self, outcome: DebugScreenshotOutcome) -> Task<UiMessage> {
        if self.active_screenshot_id == Some(outcome.id) {
            self.active_screenshot_id = None;
        }
        let cmd = CommandInvocation::new("ui.debug.completeScreenshot", outcome.to_complete_params());
        self.dispatch_gui("win:1".to_string(), "debug.screenshot".to_string(), cmd)
    }

    fn handle_kit_event(&mut self, ev: KitEvent, locked: bool) -> Task<UiMessage> {
        match ev {
            KitEvent::TriggerControl { window_id, control_id } => {
                if locked {
                    return Task::none();
                }
                self.dismiss_menus();
                let cmd = CommandInvocation::new("ui.control.trigger", json!({ "control_id": control_id }));
                self.dispatch_gui(format!("win:{window_id}"), control_id, cmd)
            }
            KitEvent::RunCommand { window_id, control_id, command_id } => {
                if locked {
                    return Task::none();
                }
                self.dismiss_menus();
                if let Some(task) = self.maybe_intercept_reading_command(control_id.as_ref(), command_id.as_ref()) {
                    return task;
                }
                let mut tasks = Vec::new();
                if command_id == "viewer.copyPath"
                    && let Some(img) = &self.snapshot.viewer.image
                {
                    tasks.push(clipboard::write(img.path.to_string_lossy().into_owned()));
                } else if command_id == "viewer.copyImage" {
                    self.copy_active_image_to_clipboard();
                }
                let cmd = CommandInvocation::new(command_id, json!({}));
                tasks.push(self.dispatch_gui(format!("win:{window_id}"), control_id, cmd));
                Task::batch(tasks)
            }
            KitEvent::DialogFieldChanged { window_id, dialog_id, field, value } => {
                let control_id = format!("dialog:{dialog_id}.field.{field}");
                let cmd = CommandInvocation::new(
                    "ui.dialog.setField",
                    json!({ "dialog_id": dialog_id, "field": field, "value": value }),
                );
                self.dispatch_gui(format!("win:{window_id}"), control_id, cmd)
            }
            KitEvent::DialogBrowseSavePath { dialog_id, field, current_path, .. } => {
                if let Some(id) = self.system_dialogs.begin(SystemDialogKind::SaveFile) {
                    self.pending_save_field = Some((dialog_id, field));
                    let fmt = self.snapshot.dialog_field_text(dialog_id, "format").to_string();
                    let spec = SystemDialogSpec::viewer_export(&current_path, &fmt);
                    return Task::perform(run_save_file_async(id, spec), UiMessage::FilePicked);
                }
                Task::none()
            }
            KitEvent::DialogBrowseOpenPath { dialog_id, field, current_path, .. } => {
                if let Some(id) = self.system_dialogs.begin(SystemDialogKind::OpenFile) {
                    self.pending_open_field = Some((dialog_id, field));
                    let title = self.snapshot.ui.tr("ui.settings.external_editor.browse_title");
                    let spec = SystemDialogSpec::external_editor_picker(&current_path, title);
                    return Task::perform(run_open_file_async(id, spec), UiMessage::FilePicked);
                }
                Task::none()
            }
            KitEvent::DialogLivePreviewToggled { window_id, dialog_id, enabled } => {
                let control_id = format!("dialog:{dialog_id}.live_preview");
                let cmd = CommandInvocation::new(
                    "ui.dialog.setLivePreview",
                    json!({ "dialog_id": dialog_id, "enabled": enabled }),
                );
                self.dispatch_gui(format!("win:{window_id}"), control_id, cmd)
            }
            KitEvent::DialogButtonPressed { window_id, dialog_id, button_id } => {
                let control_id = format!("dialog:{dialog_id}.btn.{button_id}");
                let cmd = CommandInvocation::new(
                    "ui.dialog.pressButton",
                    json!({ "dialog_id": dialog_id, "button_id": button_id }),
                );
                self.dispatch_gui(format!("win:{window_id}"), control_id, cmd)
            }
            KitEvent::DialogDragStart => {
                self.dialog_dragging = true;
                self.dialog_drag_cursor = None;
                Task::none()
            }
            KitEvent::DialogResizeStart => {
                self.dialog_resizing = true;
                self.dialog_resize_cursor = None;
                Task::none()
            }
            KitEvent::CloseContextMenu => {
                self.dismiss_menus();
                Task::none()
            }
        }
    }

    fn sync_local_thumbnails(&mut self) {
        let epoch = self.snapshot.viewer.playlist_epoch;
        if epoch != self.last_thumb_epoch {
            self.last_thumb_epoch = epoch;
            self.thumb_coord.reset_epoch(epoch);
            self.thumb_handles.clear();
        }
        if !self.snapshot.viewer.filmstrip {
            self.snapshot.thumb_handles.clear();
            return;
        }
        for ev in self.thumb_coord.poll_completed() {
            if ev.epoch == epoch {
                let h = Handle::from_rgba(ev.thumb.width, ev.thumb.height, ev.thumb.rgba8.as_ref().clone());
                self.thumb_handles.insert(ev.thumb.path, (ev.thumb.generation, h));
            }
        }
        let n = self.snapshot.viewer.playlist.len();
        if n > 0 {
            let center = self.snapshot.viewer.current_index.unwrap_or(0).min(n - 1);
            let start = center.saturating_sub(16);
            let end = (center + 24).min(n);
            let missing: Vec<PathBuf> = self.snapshot.viewer.playlist[start..end]
                .iter()
                .filter(|e| !self.thumb_handles.contains_key(&e.path))
                .map(|e| e.path.clone())
                .collect();
            if !missing.is_empty() {
                for hit in self.thumb_coord.request_visible(epoch, 112, &missing) {
                    let h = Handle::from_rgba(hit.width, hit.height, hit.rgba8.as_ref().clone());
                    self.thumb_handles.insert(hit.path, (hit.generation, h));
                }
            }
        }
        self.snapshot.thumb_handles = self.thumb_handles.clone();
    }

    fn update_visible_tiles(&mut self) {
        let mut pending = Vec::new();
        {
            let Some(img) = &self.snapshot.viewer.image else {
                self.tile_handles.clear();
                self.tile_lru.clear();
                return;
            };
            let Some(pyramid) = &img.pyramid else {
                return;
            };
            if pyramid.len() <= 1 {
                return;
            }
            let canvas_w = self.window_size.width.max(100.0);
            let canvas_h = (self.window_size.height - 96.0).max(100.0);
            let zoom = self.snapshot.viewer.effective_zoom(canvas_w, canvas_h);
            let active_lod = choose_lod(zoom, pyramid.len());
            let overview_lod = (pyramid.len() - 1) as u8;
            if active_lod >= overview_lod {
                return;
            }
            let Some(mip) = pyramid.get(usize::from(active_lod)) else {
                return;
            };

            let max_tx = mip.width.saturating_sub(1) / TILE_CONTENT_PX;
            let max_ty = mip.height.saturating_sub(1) / TILE_CONTENT_PX;
            for ty in 0..=max_ty {
                for tx in 0..=max_tx {
                    let key = (img.generation, mip.level, tx, ty);
                    if self.tile_handles.contains_key(&key) {
                        continue;
                    }
                    if !is_tile_near_viewport(
                        mip,
                        img.width,
                        img.height,
                        &self.snapshot.viewer,
                        [canvas_w, canvas_h],
                        tx,
                        ty,
                        zoom,
                    ) {
                        continue;
                    }
                    if let Some((cw, ch, rgba)) = slice_unpadded_tile(mip, tx, ty) {
                        let handle = Handle::from_rgba(cw, ch, rgba);
                        pending.push((key, (cw, ch, handle)));
                    }
                }
            }
        }
        for (key, val) in pending {
            self.insert_tile_handle(key, val);
        }
    }

    fn insert_tile_handle(&mut self, key: TileKey, val: TileEntry) {
        self.tile_handles.retain(|k, _| k.0 == key.0);
        self.tile_lru.retain(|k| k.0 == key.0);
        while self.tile_handles.len() >= MAX_ICED_CACHED_TILES {
            let Some(oldest) = self.tile_lru.pop_front() else {
                break;
            };
            self.tile_handles.remove(&oldest);
        }
        self.tile_handles.insert(key, val);
        self.tile_lru.push_back(key);
    }

    fn reconcile_windows(&mut self) -> Task<UiMessage> {
        let mut tasks = Vec::new();
        for logical in &self.snapshot.ui.windows {
            if !self.windows.values().any(|&id| id == logical.id) {
                let (native_id, task) = window::open(window_settings(
                    [self.window_size.width, self.window_size.height],
                    self.chrome.custom_titlebar,
                ));
                self.windows.insert(native_id, logical.id);
                tasks.push(task.map(UiMessage::WindowOpened));
            }
        }
        let stale: Vec<window::Id> = self
            .windows
            .iter()
            .filter(|(_, lid)| !self.snapshot.ui.windows.iter().any(|w| w.id == **lid))
            .map(|(nid, _)| *nid)
            .collect();
        for nid in stale {
            self.windows.remove(&nid);
            tasks.push(window::close(nid));
        }
        Task::batch(tasks)
    }

    fn handle_window_closed(&mut self, native_id: window::Id) -> Task<UiMessage> {
        if let Some(logical_id) = self.windows.remove(&native_id)
            && let Ok(mut guard) = self.session.lock()
        {
            let _ = guard.execute_from(
                CommandSource::Gui {
                    window_id: format!("win:{logical_id}"),
                    control_id: "window.os_close".to_string(),
                },
                CommandInvocation::new("ui.window.close", json!({ "window_id": logical_id })),
            );
            self.snapshot = UiSnapshot::from_session(&guard, None, BTreeMap::new(), &BTreeMap::new(), None, None, None);
        }
        if self.windows.is_empty() { iced::exit() } else { Task::none() }
    }
}

#[allow(clippy::too_many_arguments)]
fn is_tile_near_viewport(
    mip: &photon_image_viewer_engine::MipLevel,
    full_w: u32,
    full_h: u32,
    viewer: &photon_image_viewer_engine::ViewerState,
    canvas: [f32; 2],
    tx: u32,
    ty: u32,
    zoom: f32,
) -> bool {
    let draw_w = full_w as f32 * zoom;
    let draw_h = full_h as f32 * zoom;
    let img_x = (canvas[0] - draw_w) * 0.5 + viewer.pan[0];
    let img_y = (canvas[1] - draw_h) * 0.5 + viewer.pan[1];
    let sx = (tx * TILE_CONTENT_PX) as f32 / mip.width.max(1) as f32;
    let sy = (ty * TILE_CONTENT_PX) as f32 / mip.height.max(1) as f32;
    let sw = TILE_CONTENT_PX as f32 / mip.width.max(1) as f32;
    let sh = TILE_CONTENT_PX as f32 / mip.height.max(1) as f32;
    let x0 = img_x + sx * draw_w;
    let y0 = img_y + sy * draw_h;
    let x1 = x0 + sw * draw_w;
    let y1 = y0 + sh * draw_h;
    let margin = 512.0;
    x1 >= -margin && x0 <= canvas[0] + margin && y1 >= -margin && y0 <= canvas[1] + margin
}

fn slice_unpadded_tile(
    mip: &photon_image_viewer_engine::MipLevel,
    tile_x: u32,
    tile_y: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let sx = tile_x.checked_mul(TILE_CONTENT_PX)?;
    let sy = tile_y.checked_mul(TILE_CONTENT_PX)?;
    if sx >= mip.width || sy >= mip.height {
        return None;
    }
    let cw = (mip.width - sx).min(TILE_CONTENT_PX);
    let ch = (mip.height - sy).min(TILE_CONTENT_PX);
    let src_stride = (mip.width as usize) * 4;
    let row_bytes = (cw as usize) * 4;
    let mut out = vec![0u8; (cw as usize) * (ch as usize) * 4];
    for row in 0..ch as usize {
        let src_off = (sy as usize + row) * src_stride + (sx as usize) * 4;
        let dst_off = row * row_bytes;
        out[dst_off..dst_off + row_bytes].copy_from_slice(&mip.rgba8[src_off..src_off + row_bytes]);
    }
    Some((cw, ch, out))
}

fn window_settings(init_dims: [f32; 2], custom_titlebar: bool) -> window::Settings {
    window::Settings {
        size: Size::new(init_dims[0], init_dims[1]),
        min_size: Some(Size::new(720.0, 480.0)),
        decorations: !custom_titlebar,
        transparent: custom_titlebar,
        icon: app_window_icon(),
        #[cfg(target_os = "linux")]
        platform_specific: window::settings::PlatformSpecific {
            application_id: "photon-image-viewer".to_string(),
            ..window::settings::PlatformSpecific::default()
        },
        ..window::Settings::default()
    }
}

fn rpc_wakeup_stream() -> impl Stream<Item = UiMessage> {
    stream::channel(64, async |mut output: iced::futures::channel::mpsc::Sender<UiMessage>| {
        use iced::futures::StreamExt;
        let (tx, mut rx) = iced::futures::channel::mpsc::channel(64);
        let _ = output.send(UiMessage::RpcWakeReady(tx)).await;
        while let Some(rev) = rx.next().await {
            let _ = output.send(UiMessage::EngineUpdated(rev)).await;
        }
    })
}

fn slideshow_tick_stream() -> impl Stream<Item = UiMessage> {
    stream::channel(8, async |output: iced::futures::channel::mpsc::Sender<UiMessage>| {
        std::thread::spawn(move || {
            let mut tx = output;
            loop {
                std::thread::sleep(Duration::from_secs(2));
                if tx.try_send(UiMessage::SlideshowTick).is_err() {
                    break;
                }
            }
        });
        std::future::pending::<()>().await;
    })
}

fn map_iced_key(key: &keyboard::Key) -> Option<ShortcutKey> {
    use keyboard::key::Named;
    match key {
        keyboard::Key::Named(Named::ArrowLeft) => Some(ShortcutKey::Left),
        keyboard::Key::Named(Named::ArrowRight) => Some(ShortcutKey::Right),
        keyboard::Key::Named(Named::ArrowUp) => Some(ShortcutKey::Up),
        keyboard::Key::Named(Named::ArrowDown) => Some(ShortcutKey::Down),
        keyboard::Key::Named(Named::PageUp) => Some(ShortcutKey::PageUp),
        keyboard::Key::Named(Named::PageDown) => Some(ShortcutKey::PageDown),
        keyboard::Key::Named(Named::Home) => Some(ShortcutKey::Home),
        keyboard::Key::Named(Named::End) => Some(ShortcutKey::End),
        keyboard::Key::Named(Named::Space) => Some(ShortcutKey::Space),
        keyboard::Key::Named(Named::Delete) => Some(ShortcutKey::Delete),
        keyboard::Key::Named(Named::Escape) => Some(ShortcutKey::Escape),
        keyboard::Key::Named(Named::F1) => Some(ShortcutKey::F1),
        keyboard::Key::Named(Named::F11) => Some(ShortcutKey::F11),
        keyboard::Key::Character(s) => match s.to_ascii_lowercase().as_str() {
            "+" => Some(ShortcutKey::Plus),
            "=" => Some(ShortcutKey::Equals),
            "-" | "_" => Some(ShortcutKey::Minus),
            "," => Some(ShortcutKey::Comma),
            "/" => Some(ShortcutKey::Slash),
            "?" => Some(ShortcutKey::Question),
            "0" => Some(ShortcutKey::Digit0),
            "1" => Some(ShortcutKey::Digit1),
            "o" => Some(ShortcutKey::Char('o')),
            "e" => Some(ShortcutKey::Char('e')),
            "p" => Some(ShortcutKey::Char('p')),
            "c" => Some(ShortcutKey::Char('c')),
            "r" => Some(ShortcutKey::Char('r')),
            "l" => Some(ShortcutKey::Char('l')),
            "f" => Some(ShortcutKey::Char('f')),
            _ => None,
        },
        _ => None,
    }
}

fn apply_view_rotation(w: u32, h: u32, rgba: &[u8], turns: u8) -> (u32, u32, Vec<u8>) {
    let q = turns % 4;
    if q == 0 {
        return (w, h, rgba.to_vec());
    }
    let pipe = QuickEditPipeline { quarter_turns: q, ..Default::default() };
    apply_quick_edit_rgba(w, h, rgba.to_vec(), &pipe).unwrap_or_else(|_| (w, h, rgba.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::NOTO_SANS_REGULAR;

    #[test]
    fn embedded_noto_sans_font_is_valid_ttf_and_non_empty() {
        assert!(NOTO_SANS_REGULAR.len() > 100_000);
        assert_eq!(&NOTO_SANS_REGULAR[0..4], &[0x00, 0x01, 0x00, 0x00]);
    }
}
