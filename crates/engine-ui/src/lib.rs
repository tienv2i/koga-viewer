//! Engine-owned UI, button, control, theme, window, and dialog logical state (`L1`, zero GUI).
//!
//! Because `UiState` lives inside [`Session`], CLI, automation scripts, and any attached GUI
//! windows operate on the exact same state machine through commands (`ui.dialog.open`,
//! `ui.dialog.setField`, `ui.dialog.pressButton`, `ui.control.trigger`, `ui.theme.set`, ...).

pub mod appearance;
mod handlers;
pub mod i18n;
pub mod settings;
pub mod tokens;

use std::collections::BTreeMap;

pub use appearance::{UiAppearance, UiFontFamily, UiFontSize, UiIconSize, UiScalePreference};

pub use i18n::{I18nCatalog, Locale};
use photon_image_viewer_engine_core::registry::{CommandSpec, Install, Table, always_enabled};
use photon_image_viewer_engine_core::{EngineError, Result, Session};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
pub use settings::{AppSettings, OcrEnginePref, PreviewFilter, SettingsSlot, StartupWindowFit, attach_storage};
pub use tokens::{DesignTokens, Rgba8};

/// Theme mode shared across all synchronized GUI windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiThemeMode {
    #[default]
    System,
    Dark,
    Light,
    HighContrast,
}

impl UiThemeMode {
    /// Resolves `System` to the current OS color scheme (`Dark` or `Light`); explicit modes pass through.
    pub fn resolve(self) -> Self {
        match self {
            Self::System => detect_system_theme(),
            explicit => explicit,
        }
    }
}

/// Detects the OS color scheme (`UiThemeMode::Dark` or `UiThemeMode::Light`, falling back to `Dark`).
///
/// Results are cached for 2 seconds so per-frame `DesignTokens::from_appearance` calls have zero
/// subprocess overhead while still picking up live OS Dark/Light switches automatically.
pub fn detect_system_theme() -> UiThemeMode {
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    static CACHE: OnceLock<Mutex<Option<(Instant, UiThemeMode)>>> = OnceLock::new();
    let lock = CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = lock.lock()
        && let Some((at, mode)) = *guard
        && at.elapsed() < Duration::from_secs(2)
    {
        return mode;
    }
    let detected = probe_system_theme_now();
    if let Ok(mut guard) = lock.lock() {
        *guard = Some((Instant::now(), detected));
    }
    detected
}

fn probe_system_theme_now() -> UiThemeMode {
    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "color-scheme"])
            .output()
            && out.status.success()
        {
            let s = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
            if s.contains("prefer-dark") {
                return UiThemeMode::Dark;
            }
            if s.contains("prefer-light") || s.contains("default") {
                return UiThemeMode::Light;
            }
        }
        if let Ok(gtk_theme) = std::env::var("GTK_THEME") {
            return if gtk_theme.to_ascii_lowercase().contains("dark") {
                UiThemeMode::Dark
            } else {
                UiThemeMode::Light
            };
        }
        UiThemeMode::Dark
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("defaults").args(["read", "-g", "AppleInterfaceStyle"]).output()
            && out.status.success()
            && String::from_utf8_lossy(&out.stdout).to_ascii_lowercase().contains("dark")
        {
            return UiThemeMode::Dark;
        }
        UiThemeMode::Light
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(out) = std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "/v",
                "AppsUseLightTheme",
            ])
            .output()
            && out.status.success()
        {
            let s = String::from_utf8_lossy(&out.stdout);
            if s.contains("0x1") {
                return UiThemeMode::Light;
            }
        }
        UiThemeMode::Dark
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        UiThemeMode::Dark
    }
}

/// Shared button visual emphasis variants across all UI kits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonVariant {
    Primary,
    #[default]
    Secondary,
    Ghost,
    Danger,
}

/// Logical vector icon identifiers shared across UI kits (zero raw ASCII icons).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u16)]
pub enum IconId {
    Open = 1,
    Export = 2,
    Print = 3,
    Help = 4,
    ZoomIn = 5,
    ZoomOut = 6,
    ZoomActual = 7,
    ZoomFit = 8,
    Prev = 9,
    Play = 10,
    Pause = 11,
    Next = 12,
    RotateRight = 13,
    RotateLeft = 14,
    RotateReset = 15,
    Filmstrip = 16,
    Fullscreen = 17,
    Settings = 18,
    ChevronLeft = 19,
    ChevronRight = 20,
    ChevronUp = 200,
    Minimize = 21,
    Maximize = 22,
    Close = 23,
    Trash = 24,
    // Shared Studio & Painter chrome/tools
    Home = 25,
    NewFile = 26,
    Save = 27,
    Undo = 28,
    Redo = 29,
    Move = 30,
    Marquee = 31,
    Lasso = 32,
    Wand = 33,
    Crop = 34,
    Eyedropper = 35,
    Healing = 36,
    Brush = 37,
    Pencil = 38,
    Eraser = 39,
    Fill = 40,
    Gradient = 41,
    CloneStamp = 42,
    Blur = 43,
    Dodge = 44,
    Pen = 45,
    Text = 46,
    Shape = 47,
    Hand = 48,
    RotateView = 49,
    Layers = 50,
    Channels = 51,
    Paths = 52,
    ColorPalette = 53,
    Swatches = 54,
    Properties = 55,
    Adjustments = 56,
    Navigator = 57,
    Histogram = 58,
    History = 59,
    Brushes = 60,
    ColumnsToggle = 61,
    Swap = 62,
    ResetColors = 63,
    QuickMask = 64,
    ScreenMode = 65,
    Menu = 66,
    ChevronDown = 67,
    Eye = 68,
    EyeOff = 69,
    Lock = 70,
    LockAlpha = 71,
    Folder = 72,
    FolderOpen = 73,
    LayerMask = 74,
    ClippingMask = 75,
    Effects = 76,
    ArrowUp = 77,
    ArrowDown = 78,
    Search = 79,
    MirrorHorizontal = 80,
    GroupAdd = 81,
    Ungroup = 82,
    Check = 83,
    PathSelect = 84,
    MarqueeEllipse = 85,
    LassoPoly = 86,
    Sharpen = 87,
    Smudge = 88,
    Burn = 89,
    Sponge = 90,
    FlyoutCorner = 91,
    FreeTransform = 92,
    AlignLeft = 93,
    AlignCenterH = 94,
    AlignRight = 95,
    AlignTop = 96,
    AlignCenterV = 97,
    AlignBottom = 98,
    DistributeH = 99,
    DistributeV = 100,
    FlipV = 101,
    Plus = 102,
    Minus = 103,
    TransformSkew = 104,
    TransformDistort = 105,
    TransformPerspective = 106,
    TransformWarp = 107,
    LinkChain = 108,
    AnchorGrid = 109,
    TransformScale = 110,
    TransformRotate = 111,
    Cancel = 112,
    SelectReplace = 113,
    SelectAdd = 114,
    SelectSubtract = 115,
    SelectIntersect = 116,
    LassoMagnetic = 117,
    DirectSelect = 118,
    AddAnchor = 119,
    DeleteAnchor = 120,
    ConvertPoint = 121,
    GradientLinear = 122,
    GradientRadial = 123,
    GradientAngle = 124,
    GradientReflected = 125,
    GradientDiamond = 126,
    ViewSingle = 127,
    ViewDual = 128,
    ViewManhwa = 129,
    Translate = 130,
}

impl IconId {
    /// Stable nonzero numeric discriminator for GPU icon handle caches.
    pub const fn stable_key(self) -> u64 {
        self as u64
    }
}

/// Field widget kinds supported uniformly across modal dialogs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DialogFieldKind {
    #[default]
    Text,
    SavePath,
    OpenPath,
    Toggle,
    Select {
        options: Vec<String>,
    },
    LocalizedSelect {
        options: Vec<DialogChoice>,
    },
    Number {
        min: f64,
        max: f64,
        step: f64,
    },
    Info,
}

/// Value and label for a localized dialog choice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogChoice {
    pub value: String,
    pub label: String,
}

impl std::fmt::Display for DialogChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// Typed field schema descriptor inside [`DialogState`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DialogFieldSpec {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub label_key: Option<String>,
    #[serde(default)]
    pub kind: DialogFieldKind,
    #[serde(default)]
    pub disabled: bool,
}

/// Footer alignment slot for a [`DialogButton`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DialogButtonSlot {
    Left,
    #[default]
    Right,
}

/// One action button inside a logical [`DialogState`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DialogButton {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub label_key: Option<String>,
    pub command_id: String,
    #[serde(default)]
    pub params: Value,
    /// When `true`, merges `dialog.fields` into the command parameters before dispatch.
    pub use_dialog_fields: bool,
    pub close_on_success: bool,
    #[serde(default)]
    pub variant: ButtonVariant,
    #[serde(default)]
    pub slot: DialogButtonSlot,
}

impl DialogButton {
    /// Resolves button text against `i18n` and `locale`.
    pub fn resolved_label(&self, i18n: &I18nCatalog, locale: Locale) -> String {
        self.label_key.as_deref().map_or_else(|| self.label.clone(), |k| i18n.tr(locale, k))
    }
}

/// Reserved field key accepted by `ui.dialog.setField` to switch a tabbed dialog's active tab.
pub const DIALOG_TAB_FIELD_KEY: &str = "__active_tab";

/// Tab bar placement inside a tabbed [`DialogState`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DialogTabPlacement {
    #[default]
    Top,
    Left,
}

/// One logical tab inside a tabbed [`DialogState`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogTabSpec {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub label_key: Option<String>,
    /// Ordered field keys displayed when this tab is active.
    #[serde(default)]
    pub fields: Vec<String>,
}

impl DialogTabSpec {
    /// Resolves tab title against `i18n` and `locale`.
    pub fn resolved_label(&self, i18n: &I18nCatalog, locale: Locale) -> String {
        self.label_key.as_deref().map_or_else(|| self.label.clone(), |k| i18n.tr(locale, k))
    }
}

/// Logical state of one open dialog managed by the engine.
/// Live progress indicator attached to a non-blocking async dialog (e.g. Remove Background).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogProgress {
    pub percent: u8,
    pub label_key: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DialogState {
    pub id: u64,
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub title_key: Option<String>,
    pub confirm_command: String,
    pub fields: BTreeMap<String, Value>,
    #[serde(default)]
    pub reset_fields: BTreeMap<String, Value>,
    #[serde(default)]
    pub field_specs: Vec<DialogFieldSpec>,
    #[serde(default)]
    pub tabs: Vec<DialogTabSpec>,
    #[serde(default)]
    pub tab_placement: DialogTabPlacement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_width: Option<f32>,
    #[serde(default)]
    pub active_tab: Option<String>,
    #[serde(default)]
    pub show_live_preview: bool,
    #[serde(default)]
    pub live_preview: bool,
    #[serde(default)]
    pub preview_command: Option<String>,
    #[serde(default)]
    pub cancel_command: Option<String>,
    pub buttons: Vec<DialogButton>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<DialogProgress>,
}

impl DialogState {
    /// Resolves dialog title against `i18n` and `locale`.
    pub fn resolved_title(&self, i18n: &I18nCatalog, locale: Locale) -> String {
        self.title_key.as_deref().map_or_else(|| self.title.clone(), |k| i18n.tr(locale, k))
    }

    /// Returns typed field descriptors, synthesizing text fields when opened with legacy `fields` only.
    pub fn resolved_fields(&self, i18n: &I18nCatalog, locale: Locale) -> Vec<DialogFieldSpec> {
        if self.field_specs.is_empty() {
            return self
                .fields
                .keys()
                .map(|k| DialogFieldSpec {
                    key: k.clone(),
                    label: i18n.tr(locale, k),
                    label_key: None,
                    kind: DialogFieldKind::Text,
                    disabled: false,
                })
                .collect();
        }
        self.field_specs
            .iter()
            .map(|f| DialogFieldSpec {
                key: f.key.clone(),
                label: f.label_key.as_deref().map_or_else(|| f.label.clone(), |k| i18n.tr(locale, k)),
                label_key: f.label_key.clone(),
                kind: match &f.kind {
                    DialogFieldKind::LocalizedSelect { options } => DialogFieldKind::LocalizedSelect {
                        options: options
                            .iter()
                            .map(|option| DialogChoice {
                                value: option.value.clone(),
                                label: i18n.tr(locale, &option.label),
                            })
                            .collect(),
                    },
                    kind => kind.clone(),
                },
                disabled: f.disabled,
            })
            .collect()
    }
}

/// A named interactive control registered in the logical UI so CLI can trigger any button by ID.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControlSpec {
    pub control_id: String,
    pub label: String,
    #[serde(default)]
    pub label_key: Option<String>,
    #[serde(default)]
    pub tooltip_key: Option<String>,
    #[serde(default)]
    pub icon: Option<IconId>,
    #[serde(default)]
    pub variant: ButtonVariant,
    pub command_id: String,
    #[serde(default)]
    pub params: Value,
}

/// Control metadata returned by `ui.control.list` with live engine enablement status.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControlStatus {
    pub control_id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<IconId>,
    #[serde(default)]
    pub variant: ButtonVariant,
    pub command_id: String,
    pub params: Value,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_reason: Option<String>,
}

/// Logical window entry tracked by the engine so multiple GUI windows stay synchronized.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogicalWindow {
    pub id: u64,
    pub kind: String,
    pub title: String,
}

/// Notification banner/toast held in engine UI state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    pub id: u64,
    pub message: String,
}

/// Pending GUI framebuffer debug screenshot queued via `ui.debug.screenshot`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugScreenshotRequest {
    pub id: u64,
    pub path: String,
}

/// Completion metadata reported back by the GUI shell via `ui.debug.completeScreenshot`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugScreenshotReport {
    pub id: u64,
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
}

/// Complete logical UI state owned by the engine (pure data, no toolkit types).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UiState {
    pub theme: UiThemeMode,
    #[serde(default)]
    pub appearance: UiAppearance,
    #[serde(default)]
    pub locale: Locale,
    #[serde(skip)]
    pub i18n: I18nCatalog,
    pub active_view: String,
    pub panels: BTreeMap<String, bool>,
    pub dialogs: Vec<DialogState>,
    pub controls: BTreeMap<String, ControlSpec>,
    pub windows: Vec<LogicalWindow>,
    pub notices: Vec<Notice>,
    #[serde(default)]
    pub pending_screenshot: Option<DebugScreenshotRequest>,
    #[serde(default)]
    pub last_screenshot: Option<DebugScreenshotReport>,
    #[serde(default)]
    pub auto_hide_toolbar: bool,
    #[serde(default = "default_true_flag")]
    pub show_viewer_controls: bool,
    #[serde(default)]
    pub show_status_bar: bool,
    #[serde(default = "default_true_flag")]
    pub anti_aliasing: bool,
    #[serde(default)]
    pub preview_filter: PreviewFilter,
    #[serde(default)]
    pub ocr_translate_enabled: bool,
    pub revision: u64,
    next_id: u64,
}

const fn default_true_flag() -> bool {
    true
}

impl Default for UiState {
    fn default() -> Self {
        let mut panels = BTreeMap::new();
        panels.insert("debug_log".to_string(), true);
        let windows = vec![LogicalWindow { id: 1, kind: "main".to_string(), title: "Photon Image Viewer".to_string() }];
        let mut state = Self {
            theme: UiThemeMode::System,
            appearance: UiAppearance::default(),
            locale: Locale::En,
            i18n: I18nCatalog::default(),
            active_view: "home".to_string(),
            panels,
            dialogs: Vec::new(),
            controls: default_controls(),
            windows,
            notices: Vec::new(),
            pending_screenshot: None,
            last_screenshot: None,
            auto_hide_toolbar: false,
            show_viewer_controls: true,
            show_status_bar: false,
            anti_aliasing: true,
            preview_filter: PreviewFilter::Auto,
            ocr_translate_enabled: false,
            revision: 1,
            next_id: 2,
        };
        state.revision = 1;
        state
    }
}

fn ctrl(id: &str, label: &str, label_key: &str, cmd: &str, params: Value) -> ControlSpec {
    ControlSpec {
        control_id: id.to_string(),
        label: label.to_string(),
        label_key: Some(label_key.to_string()),
        tooltip_key: None,
        icon: None,
        variant: ButtonVariant::Secondary,
        command_id: cmd.to_string(),
        params,
    }
}

fn default_controls() -> BTreeMap<String, ControlSpec> {
    let entries = [
        ctrl("nav.home", "Home", "ui.nav.home", "ui.view.select", json!({ "view": "home" })),
        ctrl("nav.commands", "Commands", "ui.nav.commands", "ui.view.select", json!({ "view": "commands" })),
        ctrl("theme.dark", "Dark", "ui.theme.dark", "ui.theme.set", json!({ "mode": "dark" })),
        ctrl("theme.light", "Light", "ui.theme.light", "ui.theme.set", json!({ "mode": "light" })),
        ctrl(
            "theme.high_contrast",
            "High Contrast",
            "ui.theme.high_contrast",
            "ui.theme.set",
            json!({ "mode": "high_contrast" }),
        ),
        ctrl("locale.en", "English", "ui.locale.en", "ui.locale.set", json!({ "locale": "en" })),
        ctrl("locale.vi", "Tiếng Việt", "ui.locale.vi", "ui.locale.set", json!({ "locale": "vi" })),
        ctrl("history.undo", "Undo", "ui.history.undo", "engine.history.undo", json!({})),
        ctrl("history.redo", "Redo", "ui.history.redo", "engine.history.redo", json!({})),
        ctrl(
            "dialog.open_setting",
            "New Config Dialog",
            "ui.dialog.open_setting",
            "ui.dialog.open",
            json!({
                "kind": "edit_setting",
                "title": "Set Config Entry",
                "title_key": "ui.dialog.open_setting.title",
                "confirm_command": "config.set",
                "fields": { "key": "", "value": "" }
            }),
        ),
        ctrl(
            "window.open_mirror",
            "New Sync Window",
            "ui.window.open_mirror",
            "ui.window.open",
            json!({ "kind": "mirror", "title": "Photon Image Viewer (Sync View)" }),
        ),
        ctrl("debug.toggle", "Debug Log", "ui.debug.toggle", "ui.panel.toggle", json!({ "panel": "debug_log" })),
    ];
    entries.into_iter().map(|spec| (spec.control_id.clone(), spec)).collect()
}

impl UiState {
    pub fn bump_revision(&mut self) {
        self.revision = self.revision.saturating_add(1);
    }

    pub(crate) fn fresh_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    pub(crate) fn find_dialog_index(&self, dialog_id: Option<u64>) -> Result<usize> {
        match dialog_id {
            Some(id) => self
                .dialogs
                .iter()
                .position(|d| d.id == id)
                .ok_or_else(|| EngineError::Failed(format!("dialog {id} not found"))),
            None => self.dialogs.len().checked_sub(1).ok_or_else(|| EngineError::Failed("no open dialog".to_string())),
        }
    }

    /// Translates `key_or_fallback` against the active locale catalog.
    pub fn tr(&self, key_or_fallback: &str) -> String {
        self.i18n.tr(self.locale, key_or_fallback)
    }

    /// Computes live enablement and localized labels for all registered controls against `session`.
    pub fn control_statuses(&self, session: &Session) -> Vec<ControlStatus> {
        self.controls
            .values()
            .map(|c| {
                let (enabled, disabled_reason) = match session.registry().find(&c.command_id) {
                    Some(spec) => match (spec.enabled)(session) {
                        Ok(()) => (true, None),
                        Err(reason) => (false, Some(reason)),
                    },
                    None => (false, Some(format!("command `{}` is not registered", c.command_id))),
                };
                let label = c.label_key.as_deref().map_or_else(|| c.label.clone(), |k| self.tr(k));
                let tooltip = c.tooltip_key.as_deref().map(|k| self.tr(k));
                ControlStatus {
                    control_id: c.control_id.clone(),
                    label,
                    tooltip,
                    icon: c.icon,
                    variant: c.variant,
                    command_id: c.command_id.clone(),
                    params: c.params.clone(),
                    enabled,
                    disabled_reason,
                }
            })
            .collect()
    }
}

/// Registers the `UiState` + `SettingsSlot` slots and all `ui.*` / `settings.*` commands into `install`.
pub fn register(install: &mut Install) {
    install.add_slot::<UiState>();
    install.add_slot::<SettingsSlot>();
    install.add_table(ui_table());
    install.add_table(settings::settings_table());
}

/// Command table for engine-driven UI, control, theme, window, and dialog operations.
pub fn ui_table() -> Table {
    ("engine-ui", || {
        let mut specs = view_and_control_specs();
        specs.extend(dialog_and_window_specs());
        specs
    })
}

fn view_and_control_specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "ui.inspect",
            label: "Inspect UI State",
            summary: "Return the full engine-owned UI, theme, control, window, and dialog snapshot",
            params_schema: json!({ "type": "object" }),
            enabled: always_enabled,
            run: |s, _| Ok(serde_json::to_value(s.slot::<UiState>()?).unwrap_or(Value::Null)),
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "ui.theme.set",
            label: "Set Theme",
            summary: "Change the active UI theme across all synchronized windows",
            params_schema: json!({
                "type": "object",
                "required": ["mode"],
                "properties": { "mode": { "type": "string", "enum": ["dark", "light", "high_contrast"] } }
            }),
            enabled: always_enabled,
            run: handlers::cmd_theme_set,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.locale.set",
            label: "Set Locale",
            summary: "Switch active UI language/locale across Engine Core and all UI windows",
            params_schema: json!({
                "type": "object",
                "required": ["locale"],
                "properties": { "locale": { "type": "string", "enum": ["en", "vi"] } }
            }),
            enabled: always_enabled,
            run: handlers::cmd_locale_set,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.view.select",
            label: "Select View",
            summary: "Switch the active logical view/screen",
            params_schema: json!({
                "type": "object",
                "required": ["view"],
                "properties": { "view": { "type": "string" } }
            }),
            enabled: always_enabled,
            run: handlers::cmd_view_select,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.panel.set",
            label: "Set Panel Visibility",
            summary: "Open or close a named panel",
            params_schema: json!({
                "type": "object",
                "required": ["panel", "open"],
                "properties": { "panel": { "type": "string" }, "open": { "type": "boolean" } }
            }),
            enabled: always_enabled,
            run: handlers::cmd_panel_set,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.panel.toggle",
            label: "Toggle Panel Visibility",
            summary: "Toggle a named panel open/closed",
            params_schema: json!({
                "type": "object",
                "required": ["panel"],
                "properties": { "panel": { "type": "string" } }
            }),
            enabled: always_enabled,
            run: handlers::cmd_panel_toggle,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.control.list",
            label: "List UI Controls",
            summary: "List all named interactive UI controls and their live enablement",
            params_schema: json!({ "type": "object" }),
            enabled: always_enabled,
            run: |s, _| {
                let ui = s.slot::<UiState>()?;
                Ok(serde_json::to_value(ui.control_statuses(s)).unwrap_or(Value::Null))
            },
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "ui.control.trigger",
            label: "Trigger UI Control",
            summary: "Trigger any registered button/control by its control_id without mouse or keyboard",
            params_schema: json!({
                "type": "object",
                "required": ["control_id"],
                "properties": {
                    "control_id": { "type": "string" },
                    "params": { "type": "object" }
                }
            }),
            enabled: always_enabled,
            run: handlers::cmd_control_trigger,
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "ui.button.click",
            label: "Click Button",
            summary: "Trigger a button action by command_id or control_id through the engine",
            params_schema: json!({
                "type": "object",
                "properties": {
                    "control_id": { "type": "string" },
                    "command_id": { "type": "string" },
                    "params": { "type": "object" }
                }
            }),
            enabled: always_enabled,
            run: handlers::cmd_button_click,
            journal: false,
            undoable: false,
        },
    ]
}

fn dialog_and_window_specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "ui.dialog.open",
            label: "Open Dialog",
            summary: "Open a logical dialog with draft fields and addressable action buttons",
            params_schema: json!({
                "type": "object",
                "required": ["kind", "confirm_command"],
                "properties": {
                    "kind": { "type": "string" },
                    "title": { "type": "string" },
                    "confirm_command": { "type": "string" },
                    "fields": { "type": "object" },
                    "buttons": { "type": "array" }
                }
            }),
            enabled: always_enabled,
            run: handlers::cmd_dialog_open,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.dialog.setField",
            label: "Set Dialog Field",
            summary: "Update a draft field value on an open dialog",
            params_schema: json!({
                "type": "object",
                "required": ["field", "value"],
                "properties": {
                    "dialog_id": { "type": "integer" },
                    "field": { "type": "string" },
                    "value": {},
                    "skip_preview": { "type": "boolean" }
                }
            }),
            enabled: handlers::has_open_dialog,
            run: handlers::cmd_dialog_set_field,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.dialog.flushPreview",
            label: "Flush Dialog Live Preview",
            summary: "Run the open dialog's live preview command for its latest field values",
            params_schema: json!({
                "type": "object",
                "properties": { "dialog_id": { "type": "integer" } }
            }),
            enabled: handlers::has_open_dialog,
            run: handlers::cmd_dialog_flush_preview,
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "ui.dialog.pressButton",
            label: "Press Dialog Button",
            summary: "Trigger any button on an open dialog by button_id (e.g. confirm, apply, cancel)",
            params_schema: json!({
                "type": "object",
                "required": ["button_id"],
                "properties": { "dialog_id": { "type": "integer" }, "button_id": { "type": "string" } }
            }),
            enabled: handlers::has_open_dialog,
            run: handlers::cmd_dialog_press_button,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.dialog.confirm",
            label: "Confirm Dialog",
            summary: "Confirm the open dialog (shorthand for pressing `confirm`)",
            params_schema: json!({ "type": "object", "properties": { "dialog_id": { "type": "integer" } } }),
            enabled: handlers::has_open_dialog,
            run: handlers::cmd_dialog_confirm,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.dialog.cancel",
            label: "Cancel Dialog",
            summary: "Close an open dialog without committing",
            params_schema: json!({ "type": "object", "properties": { "dialog_id": { "type": "integer" } } }),
            enabled: handlers::has_open_dialog,
            run: handlers::cmd_dialog_cancel,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.dialog.reset",
            label: "Reset Dialog Fields",
            summary: "Restore draft dialog fields to their registered defaults",
            params_schema: json!({ "type": "object", "properties": { "dialog_id": { "type": "integer" } } }),
            enabled: handlers::has_open_dialog,
            run: handlers::cmd_dialog_reset,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.dialog.setLivePreview",
            label: "Toggle Dialog Live Preview",
            summary: "Enable or disable live preview for an open dialog",
            params_schema: json!({
                "type": "object",
                "required": ["enabled"],
                "properties": { "dialog_id": { "type": "integer" }, "enabled": { "type": "boolean" } }
            }),
            enabled: handlers::has_open_dialog,
            run: handlers::cmd_dialog_set_live_preview,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.window.open",
            label: "Open Window",
            summary: "Open a new synchronized GUI window tracked in UiState",
            params_schema: json!({
                "type": "object",
                "properties": { "kind": { "type": "string" }, "title": { "type": "string" } }
            }),
            enabled: always_enabled,
            run: handlers::cmd_window_open,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.window.close",
            label: "Close Window",
            summary: "Close a synchronized GUI window by id",
            params_schema: json!({
                "type": "object",
                "required": ["window_id"],
                "properties": { "window_id": { "type": "integer" } }
            }),
            enabled: always_enabled,
            run: handlers::cmd_window_close,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.notice.push",
            label: "Push Notice",
            summary: "Add a notification message to UI state",
            params_schema: json!({
                "type": "object",
                "required": ["message"],
                "properties": { "message": { "type": "string" } }
            }),
            enabled: always_enabled,
            run: handlers::cmd_notice_push,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "ui.debug.screenshot",
            label: "Queue Debug Screenshot",
            summary: "Request the active GUI shell to capture its rendered framebuffer to a PNG file",
            params_schema: json!({
                "type": "object",
                "required": ["path"],
                "properties": { "path": { "type": "string" } }
            }),
            enabled: always_enabled,
            run: handlers::cmd_debug_screenshot,
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "ui.debug.completeScreenshot",
            label: "Complete Debug Screenshot",
            summary: "Internal completion report sent by the GUI shell after writing a debug screenshot",
            params_schema: json!({
                "type": "object",
                "required": ["id", "path", "width", "height", "ok"],
                "properties": {
                    "id": { "type": "integer" },
                    "path": { "type": "string" },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" },
                    "ok": { "type": "boolean" },
                    "error": { "type": "string" }
                }
            }),
            enabled: always_enabled,
            run: handlers::cmd_debug_complete_screenshot,
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "ui.notice.clear",
            label: "Clear Notices",
            summary: "Remove all notifications from UI state",
            params_schema: json!({ "type": "object" }),
            enabled: always_enabled,
            run: |s, _| {
                let ui = s.slot_mut::<UiState>()?;
                ui.notices.clear();
                ui.bump_revision();
                Ok(json!({ "revision": ui.revision }))
            },
            journal: true,
            undoable: false,
        },
    ]
}
