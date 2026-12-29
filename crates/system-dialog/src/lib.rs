//! Shared OS / Desktop Portal System Dialog Manager (`L5`, toolkit-agnostic across `iced` & `egui`).
//!
//! Centralizes native file open/save/folder/confirm requests, unified file-extension filter specs,
//! single-active-dialog lifecycle tracking (preventing duplicate native popups), and non-blocking
//! async portal calls (`rfd::AsyncFileDialog`) so shell menus dismiss cleanly before native UI appears.

use std::path::PathBuf;

pub mod clipboard;
pub use clipboard::{ClipboardRgbaImage, SystemClipboard, sanitize_straight_rgba8};

/// Extension filter entry passed to the native OS / portal file chooser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFilterSpec {
    pub name: &'static str,
    pub extensions: &'static [&'static str],
}

/// Kind of active native system dialog tracked by [`SystemDialogManager`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemDialogKind {
    OpenFile,
    SaveFile,
    PickFolder,
}

/// Metadata for an in-flight native system modal dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveSystemDialog {
    pub id: u64,
    pub kind: SystemDialogKind,
}

/// Outcome returned when a native system file/folder dialog closes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemDialogResult {
    pub id: u64,
    pub kind: SystemDialogKind,
    pub path: Option<PathBuf>,
}

/// Parameters describing an Open / Save / Folder native dialog request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemDialogSpec {
    pub title: Option<String>,
    pub default_file_name: Option<String>,
    pub initial_directory: Option<PathBuf>,
    pub filters: Vec<FileFilterSpec>,
}

const VIEWER_IMAGE_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff", "avif", "heic", "heif", "hif", "jp2", "j2k", "j2c",
    "jpc", "jpx", "icns", "ico",
];
const PAINTER_OPEN_EXTS: &[&str] = &[
    "ora", "psd", "svg", "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "avif", "heic", "heif", "hif",
    "jp2", "j2k", "j2c", "jpc", "jpx", "icns", "ico",
];

impl SystemDialogSpec {
    /// Standard image-viewer Open dialog filter preset.
    pub fn viewer_open() -> Self {
        Self {
            title: None,
            default_file_name: None,
            initial_directory: None,
            filters: vec![FileFilterSpec { name: "Images", extensions: VIEWER_IMAGE_EXTS }],
        }
    }

    /// Standard image-viewer Export / Save As preset placing the active `format` filter first.
    pub fn viewer_export(current_path: &str, format: &str) -> Self {
        let all_filters = [
            ("png", FileFilterSpec { name: "PNG Image (.png)", extensions: &["png"] }),
            ("jpeg", FileFilterSpec { name: "JPEG Image (.jpg)", extensions: &["jpg", "jpeg"] }),
            ("webp", FileFilterSpec { name: "WebP Image (.webp)", extensions: &["webp"] }),
            ("bmp", FileFilterSpec { name: "BMP Image (.bmp)", extensions: &["bmp"] }),
            ("tiff", FileFilterSpec { name: "TIFF Image (.tiff)", extensions: &["tiff", "tif"] }),
            ("pdf", FileFilterSpec { name: "PDF Document (.pdf)", extensions: &["pdf"] }),
        ];
        let active = format.trim().to_ascii_lowercase();
        let mut filters = Vec::with_capacity(all_filters.len());
        if let Some((_, f)) = all_filters.iter().find(|(k, _)| *k == active) {
            filters.push(f.clone());
        }
        for (k, f) in &all_filters {
            if *k != active {
                filters.push(f.clone());
            }
        }
        let path = std::path::Path::new(current_path.trim());
        let initial_directory =
            path.parent().filter(|p| !p.as_os_str().is_empty() && p.is_dir()).map(std::path::Path::to_path_buf);
        let default_file_name = path.file_name().and_then(|n| n.to_str()).map(str::to_string);
        Self { title: None, default_file_name, initial_directory, filters }
    }

    /// Standard Painter Open dialog preset supporting `.ora`, `.psd`, `.svg` + raster images.
    pub fn painter_open() -> Self {
        Self {
            title: None,
            default_file_name: None,
            initial_directory: None,
            filters: vec![FileFilterSpec { name: "Painter & Images", extensions: PAINTER_OPEN_EXTS }],
        }
    }

    /// Standard Painter Export / Save As preset supporting `.ora`, `.psd`, `.svg`, `.pdf`, PNG, JPEG, WebP, TIFF/BMP.
    pub fn painter_export() -> Self {
        Self {
            title: None,
            default_file_name: Some("artwork.ora".to_string()),
            initial_directory: None,
            filters: vec![
                FileFilterSpec { name: "OpenRaster Multi-Layer (.ora)", extensions: &["ora"] },
                FileFilterSpec { name: "Adobe Photoshop (.psd)", extensions: &["psd"] },
                FileFilterSpec { name: "Scalable Vector Graphics (.svg)", extensions: &["svg"] },
                FileFilterSpec { name: "PDF Document (.pdf)", extensions: &["pdf"] },
                FileFilterSpec { name: "PNG Image (.png)", extensions: &["png"] },
                FileFilterSpec { name: "JPEG Image (.jpg)", extensions: &["jpg", "jpeg"] },
                FileFilterSpec { name: "WebP Image (.webp)", extensions: &["webp"] },
                FileFilterSpec { name: "TIFF / BMP", extensions: &["tiff", "tif", "bmp"] },
            ],
        }
    }

    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    #[must_use]
    pub fn with_file_name(mut self, file_name: impl Into<String>) -> Self {
        self.default_file_name = Some(file_name.into());
        self
    }

    #[must_use]
    pub fn with_directory(mut self, dir: PathBuf) -> Self {
        self.initial_directory = Some(dir);
        self
    }

    /// File chooser preset for picking an external editor executable/application.
    pub fn external_editor_picker(current_path: &str, title: String) -> Self {
        let trimmed = current_path.trim();
        let initial_directory = if !trimmed.is_empty() {
            let p = std::path::Path::new(trimmed);
            if p.is_dir() {
                Some(p.to_path_buf())
            } else {
                p.parent().filter(|d| !d.as_os_str().is_empty() && d.is_dir()).map(std::path::Path::to_path_buf)
            }
        } else {
            default_applications_dir()
        };
        Self { title: Some(title), default_file_name: None, initial_directory, filters: Vec::new() }
    }
}

fn default_applications_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let p = PathBuf::from("/Applications");
        if p.is_dir() {
            return Some(p);
        }
    }
    #[cfg(target_os = "linux")]
    {
        let p = PathBuf::from("/usr/bin");
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

/// Tracks active native OS dialogs cleanly so shells close transient menus, lock background UI,
/// and never open overlapping native file pickers.
#[derive(Clone, Debug, Default)]
pub struct SystemDialogManager {
    next_id: u64,
    active: Option<ActiveSystemDialog>,
}

impl SystemDialogManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` while a native OS dialog is currently open.
    pub fn is_open(&self) -> bool {
        self.active.is_some()
    }

    pub fn active(&self) -> Option<&ActiveSystemDialog> {
        self.active.as_ref()
    }

    /// Attempts to begin a native OS dialog session; returns `None` if one is already open.
    pub fn begin(&mut self, kind: SystemDialogKind) -> Option<u64> {
        if self.active.is_some() {
            return None;
        }
        self.next_id = self.next_id.saturating_add(1).max(1);
        let id = self.next_id;
        self.active = Some(ActiveSystemDialog { id, kind });
        Some(id)
    }

    /// Completes an active dialog by token `id`, returning `true` if it matched the active dialog.
    pub fn complete(&mut self, id: u64) -> bool {
        if self.active.as_ref().is_some_and(|a| a.id == id) {
            self.active = None;
            true
        } else {
            false
        }
    }

    /// Force-clears active state (e.g. if an async task is dropped on shutdown).
    pub fn cancel_active(&mut self) {
        self.active = None;
    }
}

fn configure_async_dialog(spec: &SystemDialogSpec) -> rfd::AsyncFileDialog {
    let mut dlg = rfd::AsyncFileDialog::new();
    if let Some(title) = spec.title.as_deref() {
        dlg = dlg.set_title(title);
    }
    if let Some(name) = spec.default_file_name.as_deref() {
        dlg = dlg.set_file_name(name);
    }
    if let Some(dir) = spec.initial_directory.as_deref() {
        dlg = dlg.set_directory(dir);
    }
    for f in &spec.filters {
        dlg = dlg.add_filter(f.name, f.extensions);
    }
    dlg
}

fn configure_sync_dialog(spec: &SystemDialogSpec) -> rfd::FileDialog {
    let mut dlg = rfd::FileDialog::new();
    if let Some(title) = spec.title.as_deref() {
        dlg = dlg.set_title(title);
    }
    if let Some(name) = spec.default_file_name.as_deref() {
        dlg = dlg.set_file_name(name);
    }
    if let Some(dir) = spec.initial_directory.as_deref() {
        dlg = dlg.set_directory(dir);
    }
    for f in &spec.filters {
        dlg = dlg.add_filter(f.name, f.extensions);
    }
    dlg
}

/// Runs a non-blocking async OS file open dialog (`rfd::AsyncFileDialog`).
pub async fn run_open_file_async(id: u64, spec: SystemDialogSpec) -> SystemDialogResult {
    let handle = configure_async_dialog(&spec).pick_file().await;
    SystemDialogResult { id, kind: SystemDialogKind::OpenFile, path: handle.map(|h| h.path().to_path_buf()) }
}

/// Runs a non-blocking async OS file save dialog (`rfd::AsyncFileDialog`).
pub async fn run_save_file_async(id: u64, spec: SystemDialogSpec) -> SystemDialogResult {
    let handle = configure_async_dialog(&spec).save_file().await;
    SystemDialogResult { id, kind: SystemDialogKind::SaveFile, path: handle.map(|h| h.path().to_path_buf()) }
}

/// Runs a non-blocking async OS folder chooser (`rfd::AsyncFileDialog`).
pub async fn run_pick_folder_async(id: u64, spec: SystemDialogSpec) -> SystemDialogResult {
    let handle = configure_async_dialog(&spec).pick_folder().await;
    SystemDialogResult { id, kind: SystemDialogKind::PickFolder, path: handle.map(|h| h.path().to_path_buf()) }
}

/// Launches the OS native "Open With" application chooser for `path`.
///
/// On Linux this prefers the XDG Desktop Portal `org.freedesktop.portal.OpenURI.OpenFile` with
/// `ask: true` (opening the desktop's native app chooser), falling back to `kopenwithdialog` or
/// `xdg-open` if the portal is unavailable.
pub async fn run_open_with_async(path: PathBuf) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        if open_with_via_xdg_portal_async(&path).await.is_ok() {
            return Ok(());
        }
        let path_clone = path.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(open_with_via_linux_cli_fallback(&path_clone));
        });
        loop {
            match rx.try_recv() {
                Ok(res) => return res,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    return Err("open-with worker terminated unexpectedly".to_string());
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    futures_lite::future::yield_now().await;
                    std::thread::sleep(std::time::Duration::from_millis(16));
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("rundll32.exe")
            .arg("shell32.dll,OpenAs_RunDLL")
            .arg(&path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = path;
        Err("Open With is not supported on this platform".to_string())
    }
}

#[cfg(target_os = "linux")]
async fn open_with_via_xdg_portal_async(path: &std::path::Path) -> Result<(), String> {
    use std::collections::HashMap;
    use std::fs::File;

    use zbus::zvariant::{Fd, OwnedObjectPath, Value};

    let file = File::open(path).map_err(|e| e.to_string())?;
    let conn = zbus::Connection::session().await.map_err(|e| e.to_string())?;
    let proxy = zbus::Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.OpenURI",
    )
    .await
    .map_err(|e| e.to_string())?;

    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("ask", Value::from(true));
    let _req_path: OwnedObjectPath =
        proxy.call("OpenFile", &("", Fd::from(&file), options)).await.map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn open_with_via_linux_cli_fallback(path: &std::path::Path) -> Result<(), String> {
    for bin in ["kopenwithdialog", "xdg-open"] {
        if std::process::Command::new(bin)
            .arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
    }
    Err("no Open With handler available (XDG Desktop Portal / xdg-open)".to_string())
}

/// Synchronous file open dialog helper for immediate-mode shells (`ui-egui`).
pub fn pick_file_sync(spec: &SystemDialogSpec) -> Option<PathBuf> {
    configure_sync_dialog(spec).pick_file()
}

/// Synchronous file save dialog helper for immediate-mode shells (`ui-egui`).
pub fn save_file_sync(spec: &SystemDialogSpec) -> Option<PathBuf> {
    configure_sync_dialog(spec).save_file()
}

/// Runs a non-blocking OS screen color picker (XDG Desktop Portal `PickColor` on Linux with fallbacks).
pub async fn run_pick_screen_color_async() -> Option<[u8; 4]> {
    #[cfg(target_os = "linux")]
    {
        if let Some(portal_result) = pick_color_via_xdg_portal_async().await {
            return portal_result;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(pick_color_via_linux_cli_fallbacks());
        });
        loop {
            match rx.try_recv() {
                Ok(res) => return res,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    futures_lite::future::yield_now().await;
                    std::thread::sleep(std::time::Duration::from_millis(16));
                }
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Synchronous OS screen color picker (sanctioned XDG Desktop Portal on Linux with desktop fallbacks).
pub fn pick_screen_color_sync() -> Option<[u8; 4]> {
    #[cfg(target_os = "linux")]
    {
        if let Some(portal_result) = futures_lite::future::block_on(pick_color_via_xdg_portal_async()) {
            return portal_result;
        }
        pick_color_via_linux_cli_fallbacks()
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[cfg(target_os = "linux")]
fn pick_color_via_linux_cli_fallbacks() -> Option<[u8; 4]> {
    for (bin, args) in [
        ("hyprpicker", &["-a", "-n", "-f", "hex"][..]),
        ("kdialog", &["--getcolor"][..]),
        ("zenity", &["--color-selection"][..]),
    ] {
        if let Ok(out) = std::process::Command::new(bin).args(args).output()
            && out.status.success()
            && let Ok(text) = std::str::from_utf8(&out.stdout)
            && let Some(rgba) = parse_screen_color_output(text)
        {
            return Some(rgba);
        }
    }
    None
}

/// Uses a single D-Bus session connection to call `org.freedesktop.portal.Screenshot.PickColor`
/// and await the unicast `org.freedesktop.portal.Request::Response` signal.
///
/// Returns `Some(Some(rgba))` on pick, `Some(None)` when the portal handled the request and the
/// user cancelled, or `None` when the portal is unavailable and CLI fallbacks should be tried.
#[cfg(target_os = "linux")]
async fn pick_color_via_xdg_portal_async() -> Option<Option<[u8; 4]>> {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};

    use futures_lite::StreamExt;
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    static TOKEN_SEQ: AtomicU64 = AtomicU64::new(1);

    let conn = zbus::Connection::session().await.ok()?;
    let unique_name = conn.unique_name()?.as_str();
    let sender = unique_name.trim_start_matches(':').replace('.', "_");
    let seq = TOKEN_SEQ.fetch_add(1, Ordering::Relaxed);
    let token = format!("photon_image_viewer_{}_{seq}", std::process::id());
    let expected_path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");

    let request_proxy = zbus::Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        expected_path.as_str(),
        "org.freedesktop.portal.Request",
    )
    .await
    .ok()?;
    let mut responses = request_proxy.receive_signal("Response").await.ok()?;

    let screenshot_proxy = zbus::Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Screenshot",
    )
    .await
    .ok()?;
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    let returned_path: OwnedObjectPath = screenshot_proxy.call("PickColor", &("", options)).await.ok()?;

    if returned_path.as_str() != expected_path {
        let alt_proxy = zbus::Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            returned_path.as_str(),
            "org.freedesktop.portal.Request",
        )
        .await
        .ok()?;
        responses = alt_proxy.receive_signal("Response").await.ok()?;
    }

    let Some(signal) = responses.next().await else {
        return Some(None);
    };
    let Ok((response_code, mut results)) = signal.body().deserialize::<(u32, HashMap<String, OwnedValue>)>() else {
        return Some(None);
    };
    if response_code != 0 {
        return Some(None);
    }
    let Some(color_val) = results.remove("color") else {
        return Some(None);
    };
    let Ok((r, g, b)) = <(f64, f64, f64)>::try_from(color_val) else {
        return Some(None);
    };
    Some(Some(portal_rgb_to_rgba8(r, g, b)))
}

#[cfg(any(target_os = "linux", test))]
fn portal_rgb_to_rgba8(r: f64, g: f64, b: f64) -> [u8; 4] {
    let to_u8 = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [to_u8(r), to_u8(g), to_u8(b), 255]
}

/// Parses OS screen color picker outputs: XDG Portal `(r, g, b)` floats, `#RRGGBB`, or `rgb(r,g,b)`.
pub fn parse_screen_color_output(raw: &str) -> Option<[u8; 4]> {
    let trimmed = raw.trim();
    // 1. XDG Portal D-Bus response containing `'color': <(r, g, b)>`.
    if let Some(idx) = trimmed.find("'color':") {
        let after = &trimmed[idx + 8..];
        if let (Some(open), Some(close)) = (after.find('('), after.find(')'))
            && close > open
        {
            let parts: Vec<f64> =
                after[open + 1..close].split(',').filter_map(|s| s.trim().parse::<f64>().ok()).collect();
            if parts.len() >= 3 {
                let to_u8 = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                return Some([to_u8(parts[0]), to_u8(parts[1]), to_u8(parts[2]), 255]);
            }
        }
    }
    // 2. Hex `#RRGGBB` or `RRGGBB`.
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        return Some([r, g, b, 255]);
    }
    // 3. CSS `rgb(r, g, b)` / `rgba(r, g, b, a)`.
    if let (Some(open), Some(close)) = (trimmed.find('('), trimmed.rfind(')'))
        && close > open
        && trimmed[..open].trim().to_ascii_lowercase().starts_with("rgb")
    {
        let parts: Vec<f32> =
            trimmed[open + 1..close].split(',').filter_map(|s| s.trim().parse::<f32>().ok()).collect();
        if parts.len() >= 3 {
            return Some([
                parts[0].clamp(0.0, 255.0).round() as u8,
                parts[1].clamp(0.0, 255.0).round() as u8,
                parts[2].clamp(0.0, 255.0).round() as u8,
                255,
            ]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_dialog_manager_tracks_single_active_token_and_stale_completion() {
        let mut mgr = SystemDialogManager::new();
        assert!(!mgr.is_open());

        let t1 = mgr.begin(SystemDialogKind::OpenFile);
        assert_eq!(t1, Some(1));
        assert!(mgr.is_open());

        // Cannot open a second overlapping system dialog while one is active.
        assert_eq!(mgr.begin(SystemDialogKind::SaveFile), None);

        // Stale token completion is rejected.
        assert!(!mgr.complete(999));
        assert!(mgr.is_open());

        // Matching token closes cleanly and allows opening next dialog.
        assert!(mgr.complete(1));
        assert!(!mgr.is_open());
        let t2 = mgr.begin(SystemDialogKind::SaveFile);
        assert_eq!(t2, Some(2));
        mgr.cancel_active();
        assert!(!mgr.is_open());
    }

    #[test]
    fn portal_rgb_float_converts_and_clamps_to_rgba8() {
        assert_eq!(portal_rgb_to_rgba8(0.5, 0.25, 1.0), [128, 64, 255, 255]);
        assert_eq!(portal_rgb_to_rgba8(-0.2, 1.5, 0.0), [0, 255, 0, 255]);
    }

    #[test]
    fn parses_xdg_portal_hex_and_rgb_screen_color_outputs() {
        let portal = "/org/freedesktop/portal/desktop/request/1_2/photon_image_viewer_1: org.freedesktop.portal.Request.Response (uint32 0, {'color': <(0.5, 0.25, 1.0)>})";
        assert_eq!(parse_screen_color_output(portal), Some([128, 64, 255, 255]));
        assert_eq!(parse_screen_color_output("#3a7bd5\n"), Some([0x3a, 0x7b, 0xd5, 255]));
        assert_eq!(parse_screen_color_output("rgb(10, 200, 80)"), Some([10, 200, 80, 255]));
        assert_eq!(parse_screen_color_output("cancelled"), None);
    }

    #[test]
    fn preset_specs_expose_expected_extensions_and_defaults() {
        let v = SystemDialogSpec::viewer_open();
        assert!(v.filters[0].extensions.contains(&"avif"));
        assert!(v.filters[0].extensions.contains(&"heic"));
        assert!(v.filters[0].extensions.contains(&"jp2"));
        assert!(v.filters[0].extensions.contains(&"j2k"));

        let po = SystemDialogSpec::painter_open();
        assert!(po.filters[0].extensions.contains(&"ora"));
        assert!(po.filters[0].extensions.contains(&"psd"));
        assert!(po.filters[0].extensions.contains(&"svg"));

        let pe = SystemDialogSpec::painter_export();
        assert_eq!(pe.default_file_name.as_deref(), Some("artwork.ora"));
        assert!(pe.filters.iter().any(|f| f.extensions.contains(&"psd")));
        assert!(pe.filters.iter().any(|f| f.extensions.contains(&"svg")));
        assert!(pe.filters.iter().any(|f| f.extensions.contains(&"pdf")));
        assert_eq!(pe.filters.len(), 8);
    }
}
