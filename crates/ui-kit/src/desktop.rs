//! Shared desktop session integration (`L4`, zero GUI crates):
//!
//! 1. **System font scale detection & live watching**: queries desktop font scaling
//!    (`GDK_DPI_SCALE`, XDG Desktop Portal `org.gnome.desktop.interface text-scaling-factor`,
//!    or `gsettings`) so Wayland shells scale UI consistently with the OS font scale without
//!    double-scaling X11 sessions where `winit` already reads `Xft/DPI`.
//! 2. **Wayland window chrome**: GNOME and KDE use the shared header with native decorations
//!    disabled. GNOME additionally provides button layout and double-click preferences.

#[cfg(target_os = "linux")]
use std::env;
#[cfg(target_os = "linux")]
use std::process::{Command, Stdio};
#[cfg(target_os = "linux")]
use std::sync::{Arc, Condvar, Mutex};
#[cfg(target_os = "linux")]
use std::thread::JoinHandle;
#[cfg(target_os = "linux")]
use std::time::Duration;

/// Minimum supported UI font scaling multiplier.
pub const MIN_FONT_SCALE: f32 = 0.5;
/// Maximum supported UI font scaling multiplier.
pub const MAX_FONT_SCALE: f32 = 4.0;

#[cfg(target_os = "linux")]
const CUSTOM_CSD_ENV: &str = "PHOTON_IMAGE_VIEWER_CSD";
#[cfg(target_os = "linux")]
const UI_SCALE_OVERRIDE_ENV: &str = "PHOTON_IMAGE_VIEWER_UI_SCALE";

/// Detected desktop environment family used to pick the right font/DPI scaling source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DesktopEnv {
    Gnome,
    Kde,
    Wlroots,
    #[default]
    Other,
}

/// Classifies the active desktop environment from `XDG_CURRENT_DESKTOP` / `XDG_SESSION_DESKTOP`.
pub fn classify_desktop_env(xdg_current_desktop: Option<&str>, xdg_session_desktop: Option<&str>) -> DesktopEnv {
    let matches_any = |needles: &[&str]| {
        [xdg_current_desktop, xdg_session_desktop].into_iter().flatten().any(|val| {
            val.split(':').any(|part| {
                let lower = part.trim().to_ascii_lowercase();
                needles.iter().any(|n| lower == *n || lower.contains(n))
            })
        })
    };
    if matches_any(&["gnome"]) {
        DesktopEnv::Gnome
    } else if matches_any(&["kde", "plasma"]) {
        DesktopEnv::Kde
    } else if matches_any(&["hyprland", "sway", "wlroots", "niri", "river", "wayfire"]) {
        DesktopEnv::Wlroots
    } else {
        DesktopEnv::Other
    }
}

/// Detects the current desktop environment family.
pub fn detect_desktop_env() -> DesktopEnv {
    #[cfg(target_os = "linux")]
    {
        let current = env::var("XDG_CURRENT_DESKTOP").ok();
        let session = env::var("XDG_SESSION_DESKTOP").ok();
        classify_desktop_env(current.as_deref(), session.as_deref())
    }
    #[cfg(not(target_os = "linux"))]
    {
        DesktopEnv::Other
    }
}

/// Parses KDE Plasma `~/.config/kcmfonts` (`forceFontDPI=<dpi>`) into a scale multiplier (`dpi / 96.0`).
pub fn parse_kcmfonts_dpi_scale(raw: &str) -> Option<f32> {
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("forceFontDPI=")
            && let Ok(dpi) = rest.trim().parse::<f64>()
            && dpi > 0.0
        {
            return clamp_font_scale(dpi / 96.0);
        }
    }
    None
}

/// Standard window titlebar action button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowControlButton {
    Minimize,
    Maximize,
    Close,
}

/// Action performed when double-clicking the window titlebar drag area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TitlebarDoubleClickAction {
    #[default]
    ToggleMaximize,
    Minimize,
    None,
}

/// Perimeter resize handle edge/corner for frameless client-side decorated windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowResizeEdge {
    North,
    South,
    East,
    West,
    NorthEast,
    SouthEast,
    NorthWest,
    SouthWest,
}

/// Left/right titlebar button placement parsed from GNOME `button-layout`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowButtonLayout {
    pub left: Vec<WindowControlButton>,
    pub right: Vec<WindowControlButton>,
}

impl Default for WindowButtonLayout {
    fn default() -> Self {
        Self {
            left: Vec::new(),
            right: vec![WindowControlButton::Minimize, WindowControlButton::Maximize, WindowControlButton::Close],
        }
    }
}

/// Shared layout geometry for the custom client-side window titlebar (`L4`, zero GUI).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowChromeMetrics {
    pub titlebar_height: f32,
    pub button_size: f32,
    pub button_spacing: f32,
    pub horizontal_padding: f32,
    pub resize_border: f32,
    pub icon_size: f32,
    pub app_icon_size: f32,
    pub title_font_size: f32,
    pub corner_radius: f32,
    pub shadow_margin: f32,
}

impl WindowChromeMetrics {
    /// Standard GNOME / Seamless IDE titlebar dimensions in logical pixels (scales with UI scale factor).
    pub const fn standard() -> Self {
        Self {
            titlebar_height: 38.0,
            button_size: 26.0,
            button_spacing: 6.0,
            horizontal_padding: 8.0,
            resize_border: 5.0,
            icon_size: 13.0,
            app_icon_size: 18.0,
            title_font_size: 14.5,
            corner_radius: 10.0,
            shadow_margin: 12.0,
        }
    }

    /// Total vertical chrome height consumed by the titlebar + 1px hairline divider.
    pub const fn total_top_inset(self) -> f32 {
        self.titlebar_height + 1.0
    }
}

/// Resolved window chrome configuration for the current desktop session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowChromeConfig {
    /// `true` when the app should set `decorations: false` and draw the shared `window_titlebar`.
    pub custom_titlebar: bool,
    /// Left/right button order matching GNOME `org.gnome.desktop.wm.preferences button-layout`.
    pub buttons: WindowButtonLayout,
    /// Titlebar double-click behavior matching GNOME `action-double-click-titlebar`.
    pub double_click: TitlebarDoubleClickAction,
}

impl WindowChromeConfig {
    /// Top vertical inset consumed by the custom titlebar when visible (not fullscreen).
    pub const fn active_top_inset(&self, fullscreen: bool) -> f32 {
        if self.custom_titlebar && !fullscreen { WindowChromeMetrics::standard().total_top_inset() } else { 0.0 }
    }
}

/// Snapshot of display/desktop environment variables used to decide custom CSD vs OS SSD.
#[derive(Clone, Copy, Debug, Default)]
pub struct DesktopSessionEnv<'a> {
    pub xdg_current_desktop: Option<&'a str>,
    pub xdg_session_desktop: Option<&'a str>,
    pub wayland_display: Option<&'a str>,
    pub wayland_socket: Option<&'a str>,
    pub csd_override: Option<&'a str>,
}

/// Returns `true` if the desktop environment identifiers indicate GNOME.
pub fn is_gnome_desktop(xdg_current_desktop: Option<&str>, xdg_session_desktop: Option<&str>) -> bool {
    let matches_gnome = |val: &str| {
        val.split(':').any(|part| {
            let trimmed = part.trim();
            trimmed.eq_ignore_ascii_case("gnome")
                || trimmed.to_ascii_lowercase().starts_with("gnome-")
                || trimmed.to_ascii_lowercase().ends_with("-gnome")
        })
    };
    xdg_current_desktop.is_some_and(matches_gnome) || xdg_session_desktop.is_some_and(matches_gnome)
}

/// Returns `true` when Wayland display environment variables are present and non-empty.
pub fn is_wayland_env(wayland_display: Option<&str>, wayland_socket: Option<&str>) -> bool {
    let non_empty = |v: Option<&str>| v.is_some_and(|s| !s.trim().is_empty());
    non_empty(wayland_display) || non_empty(wayland_socket)
}

/// Pure decision helper: whether to use the shared client-side `window_titlebar`.
///
/// - `PHOTON_IMAGE_VIEWER_CSD=1/true/yes` forces custom titlebar on any desktop.
/// - `PHOTON_IMAGE_VIEWER_CSD=0/false/no` keeps native OS/WM decorations everywhere.
/// - Default: request client-side decorations on GNOME and KDE Wayland.
pub fn should_use_custom_window_chrome(session: DesktopSessionEnv<'_>) -> bool {
    if let Some(raw) = session.csd_override {
        if is_truthy_env(raw) {
            return true;
        }
        if is_falsy_env(raw) {
            return false;
        }
    }
    is_wayland_env(session.wayland_display, session.wayland_socket)
        && (is_gnome_desktop(session.xdg_current_desktop, session.xdg_session_desktop)
            || classify_desktop_env(session.xdg_current_desktop, session.xdg_session_desktop) == DesktopEnv::Kde)
}

fn is_truthy_env(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed == "1" || trimmed.eq_ignore_ascii_case("true") || trimmed.eq_ignore_ascii_case("yes")
}

fn is_falsy_env(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed == "0" || trimmed.eq_ignore_ascii_case("false") || trimmed.eq_ignore_ascii_case("no")
}

/// Parses GNOME `button-layout` strings from either XDG Portal `dbus-send` output or `gsettings`.
///
/// Examples:
/// - `"'appmenu:minimize,maximize,close'\n"`
/// - `"   variant       variant          close,minimize,maximize:\n"`
pub fn parse_button_layout(raw: &str) -> Option<WindowButtonLayout> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let token = trimmed.split_whitespace().last()?.trim_matches('\'').trim_matches('"');
    let (left_raw, right_raw) = token.split_once(':')?;
    let parse_side = |side: &str| -> Vec<WindowControlButton> {
        side.split(',')
            .filter_map(|item| match item.trim().to_ascii_lowercase().as_str() {
                "minimize" => Some(WindowControlButton::Minimize),
                "maximize" => Some(WindowControlButton::Maximize),
                "close" => Some(WindowControlButton::Close),
                _ => None,
            })
            .collect()
    };
    let left = parse_side(left_raw);
    let right = parse_side(right_raw);
    if left.is_empty() && right.is_empty() {
        return None;
    }
    Some(WindowButtonLayout { left, right })
}

/// Parses GNOME `action-double-click-titlebar` setting string.
pub fn parse_double_click_action(raw: &str) -> TitlebarDoubleClickAction {
    let token = raw.trim().trim_matches('\'').trim_matches('"').to_ascii_lowercase();
    match token.as_str() {
        "toggle-maximize" | "toggle-maximize-horizontally" | "toggle-maximize-vertically" => {
            TitlebarDoubleClickAction::ToggleMaximize
        }
        "minimize" => TitlebarDoubleClickAction::Minimize,
        "none" => TitlebarDoubleClickAction::None,
        _ => TitlebarDoubleClickAction::ToggleMaximize,
    }
}

/// Detects the active window chrome configuration for this desktop session.
pub fn detect_window_chrome_config() -> WindowChromeConfig {
    #[cfg(target_os = "linux")]
    {
        let xdg_current = env::var("XDG_CURRENT_DESKTOP").ok();
        let xdg_session = env::var("XDG_SESSION_DESKTOP").ok();
        let wayland_display = env::var("WAYLAND_DISPLAY").ok();
        let wayland_socket = env::var("WAYLAND_SOCKET").ok();
        let csd_override = env::var(CUSTOM_CSD_ENV).ok();
        let custom_titlebar = should_use_custom_window_chrome(DesktopSessionEnv {
            xdg_current_desktop: xdg_current.as_deref(),
            xdg_session_desktop: xdg_session.as_deref(),
            wayland_display: wayland_display.as_deref(),
            wayland_socket: wayland_socket.as_deref(),
            csd_override: csd_override.as_deref(),
        });
        if !custom_titlebar || classify_desktop_env(xdg_current.as_deref(), xdg_session.as_deref()) == DesktopEnv::Kde {
            return WindowChromeConfig { custom_titlebar, ..WindowChromeConfig::default() };
        }
        let buttons = query_portal_button_layout().or_else(query_gsettings_button_layout).unwrap_or_default();
        let double_click = query_gsettings_double_click_action().unwrap_or_default();
        WindowChromeConfig { custom_titlebar: true, buttons, double_click }
    }
    #[cfg(not(target_os = "linux"))]
    {
        WindowChromeConfig::default()
    }
}

/// Clamps a raw floating-point font scale factor into [`MIN_FONT_SCALE`]..=[`MAX_FONT_SCALE`].
pub fn clamp_font_scale(raw: f64) -> Option<f32> {
    if !raw.is_finite() || raw <= 0.0 {
        return None;
    }
    Some((raw as f32).clamp(MIN_FONT_SCALE, MAX_FONT_SCALE))
}

/// Parses `dbus-send --print-reply=literal` output for a `double` setting value.
///
/// Example input: `"   variant       variant          double 1.15\n"`.
pub fn parse_portal_double(output: &str) -> Option<f32> {
    let tokens: Vec<&str> = output.split_whitespace().collect();
    for pair in tokens.windows(2) {
        if pair[0] == "double"
            && let Ok(val) = pair[1].parse::<f64>()
        {
            return clamp_font_scale(val);
        }
    }
    None
}

/// Parses `gsettings get` (`"1.15"`) or `gsettings monitor` (`"text-scaling-factor: 1.15"`) output.
pub fn parse_gsettings_scale(output: &str) -> Option<f32> {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = trimmed.rsplit(':').next().unwrap_or(trimmed).trim();
    let val = candidate.parse::<f64>().ok()?;
    clamp_font_scale(val)
}

/// Returns `true` if the current process is targeting a Wayland display session.
pub fn is_wayland_session() -> bool {
    #[cfg(target_os = "linux")]
    {
        let display = env::var("WAYLAND_DISPLAY").ok();
        let socket = env::var("WAYLAND_SOCKET").ok();
        is_wayland_env(display.as_deref(), socket.as_deref())
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

#[cfg(target_os = "linux")]
fn detect_env_font_scale_override() -> Option<f32> {
    if let Ok(raw) = env::var(UI_SCALE_OVERRIDE_ENV)
        && let Ok(val) = raw.trim().parse::<f64>()
        && let Some(scale) = clamp_font_scale(val)
    {
        return Some(scale);
    }
    if let Ok(raw) = env::var("GDK_DPI_SCALE")
        && let Ok(val) = raw.trim().parse::<f64>()
        && let Some(scale) = clamp_font_scale(val)
    {
        return Some(scale);
    }
    if let Ok(raw) = env::var("QT_FONT_DPI")
        && let Ok(dpi) = raw.trim().parse::<f64>()
        && dpi > 0.0
        && let Some(scale) = clamp_font_scale(dpi / 96.0)
    {
        return Some(scale);
    }
    None
}

#[cfg(target_os = "linux")]
fn query_kde_kcmfonts_scale() -> Option<f32> {
    let base = env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| env::var("HOME").ok().map(|home| format!("{home}/.config")))?;
    let content = std::fs::read_to_string(format!("{base}/kcmfonts")).ok()?;
    parse_kcmfonts_dpi_scale(&content)
}

/// Detects the OS/desktop text scaling multiplier (e.g. `1.15` for GNOME `text-scaling-factor`,
/// or `forceFontDPI / 96` on KDE Plasma) without cross-reading GNOME settings on non-GNOME DEs.
pub fn detect_system_font_scale() -> f32 {
    #[cfg(target_os = "linux")]
    {
        if let Some(scale) = detect_env_font_scale_override() {
            return scale;
        }
        match detect_desktop_env() {
            DesktopEnv::Gnome => {
                query_portal_text_scaling_factor().or_else(query_gsettings_text_scaling_factor).unwrap_or(1.0)
            }
            DesktopEnv::Kde => query_kde_kcmfonts_scale().unwrap_or(1.0),
            DesktopEnv::Wlroots | DesktopEnv::Other => 1.0,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        1.0
    }
}

/// Returns the additional UI scale multiplier to apply on top of `winit`'s `window.scale_factor()`.
///
/// - On Linux **Wayland**, `winit` reports only the output DPI scale and ignores desktop
///   `text-scaling-factor` / `GDK_DPI_SCALE`, so this returns [`detect_system_font_scale`].
/// - On Linux **X11**, `winit` already reads `Xft/DPI` from XSettings/xrdb (which includes
///   GNOME's `text-scaling-factor`), so this returns `1.0` to avoid double-scaling.
pub fn effective_ui_scale_multiplier() -> f32 {
    if is_wayland_session() { detect_system_font_scale() } else { 1.0 }
}

/// Resolves the effective UI scale multiplier from a user [`photon_image_viewer_engine_ui::UiScalePreference`]
/// and the live OS scale multiplier (`system_multiplier`).
pub fn resolve_ui_scale(pref: photon_image_viewer_engine_ui::UiScalePreference, system_multiplier: f32) -> f32 {
    pref.fixed_multiplier().unwrap_or(system_multiplier).clamp(MIN_FONT_SCALE, MAX_FONT_SCALE)
}

#[cfg(target_os = "linux")]
fn query_portal_button_layout() -> Option<WindowButtonLayout> {
    let out = Command::new("dbus-send")
        .args([
            "--reply-timeout=150",
            "--print-reply=literal",
            "--dest=org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings.Read",
            "string:org.gnome.desktop.wm.preferences",
            "string:button-layout",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    parse_button_layout(&text)
}

#[cfg(target_os = "linux")]
fn query_gsettings_button_layout() -> Option<WindowButtonLayout> {
    let out = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.wm.preferences", "button-layout"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    parse_button_layout(&text)
}

#[cfg(target_os = "linux")]
fn query_gsettings_double_click_action() -> Option<TitlebarDoubleClickAction> {
    let out = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.wm.preferences", "action-double-click-titlebar"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    Some(parse_double_click_action(&text))
}

#[cfg(target_os = "linux")]
fn query_portal_text_scaling_factor() -> Option<f32> {
    let out = Command::new("dbus-send")
        .args([
            "--reply-timeout=150",
            "--print-reply=literal",
            "--dest=org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings.Read",
            "string:org.gnome.desktop.interface",
            "string:text-scaling-factor",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    parse_portal_double(&text)
}

#[cfg(target_os = "linux")]
fn query_gsettings_text_scaling_factor() -> Option<f32> {
    let out = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "text-scaling-factor"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    parse_gsettings_scale(&text)
}

/// Guard handle for a live desktop font-scale watcher on Wayland sessions.
///
/// Dropping this handle wakes and joins the background watcher thread cleanly without leaving
/// any child processes behind (even if the process exits via signal).
pub struct FontScaleWatcher {
    #[cfg(target_os = "linux")]
    stop: Arc<(Mutex<bool>, Condvar)>,
    #[cfg(target_os = "linux")]
    thread: Option<JoinHandle<()>>,
}

#[cfg(target_os = "linux")]
impl Drop for FontScaleWatcher {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.stop;
        if let Ok(mut stopped) = lock.lock() {
            *stopped = true;
            cvar.notify_all();
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

/// Spawns a lightweight live desktop font-scale watcher on Linux Wayland sessions.
///
/// Queries the XDG Desktop Portal / `gsettings` periodically (no long-lived child process that
/// could be orphaned on `SIGTERM`) and notifies `on_change` whenever the font scale changes.
/// Returns `None` outside Wayland (e.g. X11 where `winit` handles live `_XSETTINGS_SETTINGS`
/// DPI notifications natively).
pub fn spawn_wayland_font_scale_watcher<F>(on_change: F) -> Option<FontScaleWatcher>
where
    F: Fn(f32) + Send + 'static,
{
    #[cfg(target_os = "linux")]
    {
        if !is_wayland_session() {
            return None;
        }
        if detect_env_font_scale_override().is_some() {
            return None;
        }
        if matches!(detect_desktop_env(), DesktopEnv::Wlroots | DesktopEnv::Other) {
            return None;
        }
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let stop_bg = Arc::clone(&stop);
        let mut last = detect_system_font_scale();
        let thread = std::thread::Builder::new()
            .name("koga-font-scale-watch".to_string())
            .spawn(move || {
                let (lock, cvar) = &*stop_bg;
                loop {
                    let Ok(guard) = lock.lock() else {
                        break;
                    };
                    if *guard {
                        break;
                    }
                    let Ok((guard, _)) = cvar.wait_timeout(guard, Duration::from_secs(2)) else {
                        break;
                    };
                    if *guard {
                        break;
                    }
                    drop(guard);
                    let next = detect_system_font_scale();
                    if (next - last).abs() > 0.001 {
                        last = next;
                        on_change(next);
                    }
                }
            })
            .ok()?;
        Some(FontScaleWatcher { stop, thread: Some(thread) })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = on_change;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gnome_desktop_detection_handles_variants() {
        assert!(is_gnome_desktop(Some("GNOME"), None));
        assert!(is_gnome_desktop(Some("ubuntu:GNOME"), None));
        assert!(is_gnome_desktop(Some("pop:GNOME"), None));
        assert!(is_gnome_desktop(None, Some("gnome")));
        assert!(is_gnome_desktop(None, Some("gnome-wayland")));
        assert!(!is_gnome_desktop(Some("KDE"), Some("plasma")));
        assert!(!is_gnome_desktop(Some("Hyprland"), None));
        assert!(!is_gnome_desktop(None, None));
    }

    #[test]
    fn custom_chrome_enables_automatically_on_gnome_wayland_unless_overridden() {
        let gnome_wayland = DesktopSessionEnv {
            xdg_current_desktop: Some("GNOME"),
            xdg_session_desktop: Some("gnome"),
            wayland_display: Some("wayland-0"),
            wayland_socket: None,
            csd_override: None,
        };
        assert!(should_use_custom_window_chrome(gnome_wayland));
        assert!(!should_use_custom_window_chrome(DesktopSessionEnv { csd_override: Some("0"), ..gnome_wayland }));
        assert!(!should_use_custom_window_chrome(DesktopSessionEnv { wayland_display: None, ..gnome_wayland }));
    }

    #[test]
    fn kde_wayland_requests_client_decorations_unless_disabled() {
        let kde = DesktopSessionEnv {
            xdg_current_desktop: Some("KDE"),
            xdg_session_desktop: None,
            wayland_display: Some("wayland-1"),
            wayland_socket: None,
            csd_override: None,
        };
        assert!(should_use_custom_window_chrome(kde));
        assert!(should_use_custom_window_chrome(DesktopSessionEnv {
            xdg_current_desktop: None,
            xdg_session_desktop: Some("plasma"),
            ..kde
        }));
        assert!(!should_use_custom_window_chrome(DesktopSessionEnv { csd_override: Some("0"), ..kde }));
        assert!(!should_use_custom_window_chrome(DesktopSessionEnv { wayland_display: None, ..kde }));
        let sway = DesktopSessionEnv { xdg_current_desktop: Some("sway"), ..kde };
        assert!(!should_use_custom_window_chrome(sway));
        assert!(should_use_custom_window_chrome(DesktopSessionEnv { csd_override: Some("1"), ..sway }));
    }

    #[test]
    fn parses_gnome_button_layout_and_double_click_preferences() {
        let right = parse_button_layout("   variant       variant          appmenu:minimize,maximize,close\n");
        assert_eq!(
            right,
            Some(WindowButtonLayout {
                left: vec![],
                right: vec![WindowControlButton::Minimize, WindowControlButton::Maximize, WindowControlButton::Close],
            })
        );
        let left = parse_button_layout("'close,minimize,maximize:'\n");
        assert_eq!(
            left,
            Some(WindowButtonLayout {
                left: vec![WindowControlButton::Close, WindowControlButton::Minimize, WindowControlButton::Maximize],
                right: vec![],
            })
        );
        assert_eq!(parse_button_layout("invalid"), None);
        assert_eq!(parse_double_click_action("'toggle-maximize'\n"), TitlebarDoubleClickAction::ToggleMaximize);
        assert_eq!(parse_double_click_action("'minimize'"), TitlebarDoubleClickAction::Minimize);
        assert_eq!(parse_double_click_action("'none'"), TitlebarDoubleClickAction::None);
    }

    #[test]
    fn parses_portal_and_gsettings_font_scale_values() {
        assert_eq!(parse_portal_double("   variant       variant          double 1.15\n"), Some(1.15));
        assert_eq!(parse_portal_double("variant variant double 1.25"), Some(1.25));
        assert_eq!(parse_portal_double("variant variant uint32 1"), None);
        assert_eq!(parse_gsettings_scale("1.1499999999999999\n"), Some(1.15));
        assert_eq!(parse_gsettings_scale("text-scaling-factor: 1.25\n"), Some(1.25));
        assert_eq!(parse_gsettings_scale("text-scaling-factor: 0.2"), Some(MIN_FONT_SCALE));
        assert_eq!(parse_gsettings_scale("text-scaling-factor: 9.0"), Some(MAX_FONT_SCALE));
        assert_eq!(parse_gsettings_scale("not-a-number"), None);
    }

    #[test]
    fn classifies_desktop_environments_and_parses_kde_kcmfonts_dpi() {
        assert_eq!(classify_desktop_env(Some("ubuntu:GNOME"), None), DesktopEnv::Gnome);
        assert_eq!(classify_desktop_env(Some("KDE"), Some("plasma")), DesktopEnv::Kde);
        assert_eq!(classify_desktop_env(Some("Hyprland"), None), DesktopEnv::Wlroots);
        assert_eq!(classify_desktop_env(Some("sway"), None), DesktopEnv::Wlroots);
        assert_eq!(classify_desktop_env(Some("XFCE"), None), DesktopEnv::Other);
        assert_eq!(parse_kcmfonts_dpi_scale("[General]\nforceFontDPI=120\n"), Some(1.25));
        assert_eq!(parse_kcmfonts_dpi_scale("[General]\nforceFontDPI=0\n"), None);
        assert_eq!(parse_kcmfonts_dpi_scale("[General]\nantiAliasing=true\n"), None);
        assert_eq!(resolve_ui_scale(photon_image_viewer_engine_ui::UiScalePreference::Auto, 1.15), 1.15);
        assert_eq!(resolve_ui_scale(photon_image_viewer_engine_ui::UiScalePreference::Scale125, 1.15), 1.25);
        assert_eq!(resolve_ui_scale(photon_image_viewer_engine_ui::UiScalePreference::Scale85, 1.0), 0.85);
    }
}
