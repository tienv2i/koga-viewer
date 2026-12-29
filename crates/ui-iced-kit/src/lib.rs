//! Shared domain-agnostic `iced` UI-Kit (`L5`) for `Photon Image Viewer`.
//!
//! Provides unified [`ThemeTokens`], embedded `Noto Sans` font (zero system `fontdb`), [`ImageStage`],
//! modal dialog chrome, floating capsule pill bar, and `ui-kit`-backed controls with zero Viewer domain coupling.

pub mod image_stage;
pub mod kit;
pub mod overlay_tooltip;
pub mod pill;
pub mod quick_edit_kit;
pub mod scrollbar;
pub mod shader_stage;
pub mod stepper;
pub mod theme;
pub mod titlebar;

use iced::futures::Stream;
use iced::futures::sink::SinkExt;
use iced::{Font, Subscription, stream};
use photon_image_viewer_engine_ui::ControlStatus;
pub use photon_image_viewer_ui_kit::{
    WindowChromeConfig, WindowChromeMetrics, detect_window_chrome_config, effective_ui_scale_multiplier,
    resolve_ui_scale,
};
use serde_json::Value;

pub use image_stage::{ImageStage, MultiPageStage, PageQuad, TileQuad};
pub use overlay_tooltip::overlay_safe_tooltip;
pub use pill::{action_icon_button, floating_pill_bar, vector_icon_widget};
pub use scrollbar::{OverlayScrollbar, overlay_scrollbar};
pub use shader_stage::{GeminiShaderParams, ShaderImageStage, uses_shader_filter, uses_shader_stage};
pub use stepper::{NumberStepper, number_stepper};
pub use theme::{ThemeTokens, to_iced_color};
pub use titlebar::{
    WindowChromeEvent, handle_window_chrome_event, unified_header_bar, unified_header_right_inset,
    window_control_cluster, window_titlebar, wrap_with_window_chrome, wrap_with_window_frame,
};

/// Embedded Noto Sans Regular font (`NotoSans-Regular.ttf`) — no system `fontdb` scan.
pub const NOTO_SANS_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf");
/// Embedded Adwaita Sans Regular font (`AdwaitaSans-Regular.ttf`).
pub const ADWAITA_SANS_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/AdwaitaSans-Regular.ttf");
/// Embedded Noto Serif Regular font (`NotoSerif-Regular.ttf`).
pub const NOTO_SERIF_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/NotoSerif-Regular.ttf");
/// All bundled UI fonts registered at `iced` startup (0 ms OS font scan).
pub const BUNDLED_UI_FONTS: &[&[u8]] = &[NOTO_SANS_REGULAR, ADWAITA_SANS_REGULAR, NOTO_SERIF_REGULAR];

/// Default font configured on the `iced` runtime.
pub const DEFAULT_FONT: Font = Font::with_name("Noto Sans");

/// Maps a [`photon_image_viewer_engine_ui::UiFontFamily`] to its bundled [`iced::Font`].
pub const fn ui_font(family: photon_image_viewer_engine_ui::UiFontFamily) -> Font {
    Font::with_name(family.family_name())
}

/// Embedded 128×128 PNG application icon for `Photon Image Viewer`.
pub const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/photon-image-viewer.png");

/// Decodes the embedded application icon into an [`iced::window::Icon`] for OS dock/taskbar/window frames.
pub fn app_window_icon() -> Option<iced::window::Icon> {
    let (w, h, rgba) = photon_image_viewer_codecs::decode_png_rgba8(APP_ICON_PNG)?;
    iced::window::icon::from_rgba(rgba, w, h).ok()
}

/// Decodes the embedded application icon into an [`iced::widget::image::Handle`] for custom titlebars.
pub fn app_icon_handle() -> Option<iced::widget::image::Handle> {
    let (w, h, rgba) = photon_image_viewer_codecs::decode_png_rgba8(APP_ICON_PNG)?;
    Some(iced::widget::image::Handle::from_rgba(w, h, rgba))
}

/// Domain-agnostic trait supplying `ControlStatus` and UI lock state to shared `kit` controls.
pub trait ControlLookup {
    fn control(&self, id: &str) -> Option<&ControlStatus>;
    fn is_ui_locked(&self) -> bool;
}

/// Generic intent events emitted by `photon-image-viewer-ui-iced-kit` widgets for the host shell to dispatch.
#[derive(Clone, Debug)]
pub enum KitEvent {
    TriggerControl { window_id: u64, control_id: String },
    RunCommand { window_id: u64, control_id: String, command_id: String },
    DialogButtonPressed { window_id: u64, dialog_id: u64, button_id: String },
    DialogFieldChanged { window_id: u64, dialog_id: u64, field: String, value: Value },
    DialogBrowseSavePath { window_id: u64, dialog_id: u64, field: String, current_path: String },
    DialogBrowseOpenPath { window_id: u64, dialog_id: u64, field: String, current_path: String },
    DialogLivePreviewToggled { window_id: u64, dialog_id: u64, enabled: bool },
    DialogDragStart,
    DialogResizeStart,
    CloseContextMenu,
}

/// Result returned by [`capture_window_screenshot_task`] ready for `ui.debug.completeScreenshot`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugScreenshotOutcome {
    pub id: u64,
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub ok: bool,
    pub error: Option<String>,
}

impl DebugScreenshotOutcome {
    pub fn to_complete_params(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "path": self.path,
            "width": self.width,
            "height": self.height,
            "ok": self.ok,
            "error": self.error,
        })
    }
}

/// Captures the active `iced` GUI window framebuffer and saves it cleanly as PNG via `photon-image-viewer-codecs`.
pub fn capture_window_screenshot_task<M: Send + 'static>(
    req: photon_image_viewer_engine_ui::DebugScreenshotRequest,
    map: fn(DebugScreenshotOutcome) -> M,
) -> iced::Task<M> {
    iced::window::oldest()
        .then(|id_opt| match id_opt {
            Some(id) => iced::window::screenshot(id).map(Some),
            None => iced::Task::done(None),
        })
        .map(move |shot_opt| {
            let outcome = match shot_opt {
                Some(shot) => {
                    let out_path = std::path::PathBuf::from(&req.path);
                    match photon_image_viewer_codecs::save_rgba8_png(
                        &out_path,
                        shot.size.width,
                        shot.size.height,
                        &shot.rgba,
                    ) {
                        Ok(_) => DebugScreenshotOutcome {
                            id: req.id,
                            path: req.path.clone(),
                            width: shot.size.width,
                            height: shot.size.height,
                            ok: true,
                            error: None,
                        },
                        Err(e) => DebugScreenshotOutcome {
                            id: req.id,
                            path: req.path.clone(),
                            width: shot.size.width,
                            height: shot.size.height,
                            ok: false,
                            error: Some(e.to_string()),
                        },
                    }
                }
                None => DebugScreenshotOutcome {
                    id: req.id,
                    path: req.path.clone(),
                    width: 0,
                    height: 0,
                    ok: false,
                    error: Some("no active iced window found for screenshot".to_string()),
                },
            };
            map(outcome)
        })
}

/// Subscribes to live desktop font-scale changes (`org.gnome.desktop.interface text-scaling-factor`)
/// on Linux Wayland sessions where `winit` only reports monitor DPI scale.
///
/// Returns [`Subscription::none`] on X11/XWayland/Windows/macOS where the platform windowing backend
/// already tracks live DPI scaling natively.
pub fn system_font_scale_subscription() -> Subscription<f32> {
    if !photon_image_viewer_ui_kit::is_wayland_session() {
        return Subscription::none();
    }
    Subscription::run(wayland_font_scale_stream)
}

fn wayland_font_scale_stream() -> impl Stream<Item = f32> {
    stream::channel(8, async |mut output: iced::futures::channel::mpsc::Sender<f32>| {
        use iced::futures::StreamExt;
        let (tx, mut rx) = iced::futures::channel::mpsc::channel(8);
        let Some(_watcher) = photon_image_viewer_ui_kit::spawn_wayland_font_scale_watcher(move |scale| {
            let mut sender = tx.clone();
            let _ = sender.try_send(scale);
        }) else {
            return;
        };
        while let Some(scale) = rx.next().await {
            if output.send(scale).await.is_err() {
                break;
            }
        }
    })
}
