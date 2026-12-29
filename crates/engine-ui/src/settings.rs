//! Persistent user settings (`L1`, zero GUI) for startup fit, theme, appearance, and locale.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use photon_image_viewer_engine_core::registry::{CommandSpec, Table, always_enabled, parse_params};
use photon_image_viewer_engine_core::{CommandInvocation, EngineError, Result, Session};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    ButtonVariant, DialogButton, DialogButtonSlot, DialogChoice, DialogFieldKind, DialogFieldSpec, DialogTabSpec,
    Locale, UiAppearance, UiFontFamily, UiFontSize, UiIconSize, UiScalePreference, UiState, UiThemeMode,
};

/// Startup window sizing behavior when an initial image is passed at launch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupWindowFit {
    #[default]
    AutoFit,
    FixedSize,
    Maximized,
}

impl StartupWindowFit {
    pub const ALL_IDS: &'static [&'static str] = &["auto_fit", "fixed_size", "maximized"];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AutoFit => "auto_fit",
            Self::FixedSize => "fixed_size",
            Self::Maximized => "maximized",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto_fit" | "autofit" | "auto" => Some(Self::AutoFit),
            "fixed_size" | "fixed" => Some(Self::FixedSize),
            "maximized" | "max" => Some(Self::Maximized),
            _ => None,
        }
    }
}

/// Sampling filter used when previewing and zooming images on the canvas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewFilter {
    /// Smooth sampling when zoomed out / normal, crisp pixel sampling at `>= 400%` zoom.
    #[default]
    Auto,
    /// Smooth bilinear interpolation at all zoom levels.
    Bilinear,
    /// Crisp nearest-neighbor sampling at all zoom levels.
    Nearest,
    /// Pixel-art friendly sharp bilinear WGSL shader.
    SharpBilinear,
    /// Catmull-Rom 4×4 bicubic WGSL shader.
    Bicubic,
    /// Lanczos 3-lobe 6×6 WGSL shader.
    Lanczos3,
}

impl PreviewFilter {
    pub const ALL: &'static [Self] =
        &[Self::Auto, Self::Bilinear, Self::Nearest, Self::SharpBilinear, Self::Bicubic, Self::Lanczos3];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Bilinear => "bilinear",
            Self::Nearest => "nearest",
            Self::SharpBilinear => "sharp_bilinear",
            Self::Bicubic => "bicubic",
            Self::Lanczos3 => "lanczos3",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Auto => "ui.settings.preview_filter.auto",
            Self::Bilinear => "ui.settings.preview_filter.bilinear",
            Self::Nearest => "ui.settings.preview_filter.nearest",
            Self::SharpBilinear => "ui.settings.preview_filter.sharp_bilinear",
            Self::Bicubic => "ui.settings.preview_filter.bicubic",
            Self::Lanczos3 => "ui.settings.preview_filter.lanczos3",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "bilinear" | "linear" | "smooth" => Some(Self::Bilinear),
            "nearest" | "crisp" | "pixel" => Some(Self::Nearest),
            "sharp_bilinear" | "sharp-bilinear" => Some(Self::SharpBilinear),
            "bicubic" | "catmull_rom" => Some(Self::Bicubic),
            "lanczos3" | "lanczos" => Some(Self::Lanczos3),
            _ => None,
        }
    }

    /// Resolves whether basic linear filtering (`true`) or nearest-neighbor (`false`) should be used for `zoom`.
    pub fn use_linear(self, zoom: f32) -> bool {
        match self {
            Self::Auto => !zoom.is_finite() || zoom < 4.0,
            Self::Bilinear | Self::SharpBilinear | Self::Bicubic | Self::Lanczos3 => true,
            Self::Nearest => false,
        }
    }
}

const fn default_true() -> bool {
    true
}

const fn default_ai_auto_unload_secs() -> u32 {
    120
}

fn default_ocr_source_lang() -> String {
    "eng".to_string()
}

fn default_ocr_target_lang() -> String {
    "vi".to_string()
}

/// Default OCR engine preference stored in [`AppSettings`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OcrEnginePref {
    #[default]
    Tesseract,
    MangaOcr,
    RapidOcr,
}

impl OcrEnginePref {
    pub const ALL: &'static [Self] = &[Self::Tesseract, Self::MangaOcr, Self::RapidOcr];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tesseract => "tesseract",
            Self::MangaOcr => "manga_ocr",
            Self::RapidOcr => "rapidocr",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Tesseract => "ui.settings.ocr.engine.tesseract",
            Self::MangaOcr => "ui.settings.ocr.engine.manga_ocr",
            Self::RapidOcr => "ui.settings.ocr.engine.rapidocr",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "tesseract" => Some(Self::Tesseract),
            "manga_ocr" => Some(Self::MangaOcr),
            "rapidocr" => Some(Self::RapidOcr),
            _ => None,
        }
    }
}

/// Persisted user preferences for Photon Image Viewer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub startup_fit: StartupWindowFit,
    #[serde(default)]
    pub theme: UiThemeMode,
    #[serde(default)]
    pub appearance: UiAppearance,
    #[serde(default)]
    pub locale: Locale,
    #[serde(default)]
    pub auto_hide_toolbar: bool,
    #[serde(default = "default_true")]
    pub show_viewer_controls: bool,
    #[serde(default)]
    pub show_status_bar: bool,
    #[serde(default = "default_true")]
    pub anti_aliasing: bool,
    #[serde(default)]
    pub preview_filter: Option<PreviewFilter>,
    #[serde(default)]
    pub ocr_translate_enabled: bool,
    #[serde(default)]
    pub ocr_default_engine: OcrEnginePref,
    #[serde(default = "default_ocr_source_lang")]
    pub ocr_source_lang: String,
    #[serde(default = "default_ocr_target_lang")]
    pub ocr_target_lang: String,
    #[serde(default = "default_ai_auto_unload_secs")]
    pub ai_auto_unload_secs: u32,
    #[serde(default)]
    pub external_editor: String,
}

impl AppSettings {
    /// Resolves the active [`PreviewFilter`], falling back to legacy `anti_aliasing` when unset.
    pub fn effective_preview_filter(&self) -> PreviewFilter {
        self.preview_filter.unwrap_or(if self.anti_aliasing { PreviewFilter::Bilinear } else { PreviewFilter::Nearest })
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            startup_fit: StartupWindowFit::default(),
            theme: UiThemeMode::default(),
            appearance: UiAppearance::default(),
            locale: Locale::default(),
            auto_hide_toolbar: false,
            show_viewer_controls: true,
            show_status_bar: false,
            anti_aliasing: true,
            preview_filter: Some(PreviewFilter::Auto),
            ocr_translate_enabled: false,
            ocr_default_engine: OcrEnginePref::default(),
            ocr_source_lang: default_ocr_source_lang(),
            ocr_target_lang: default_ocr_target_lang(),
            ai_auto_unload_secs: default_ai_auto_unload_secs(),
            external_editor: String::new(),
        }
    }
}

impl AppSettings {
    /// Resolves the default user config file path (`$XDG_CONFIG_HOME/photon-image-viewer/settings.json`).
    pub fn default_path() -> Option<PathBuf> {
        if let Ok(custom) = std::env::var("PHOTON_IMAGE_VIEWER_SETTINGS")
            && !custom.trim().is_empty()
        {
            return Some(PathBuf::from(custom));
        }
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
            && !xdg.trim().is_empty()
        {
            return Some(PathBuf::from(xdg).join("photon-image-viewer/settings.json"));
        }
        if let Ok(home) = std::env::var("HOME")
            && !home.trim().is_empty()
        {
            return Some(PathBuf::from(home).join(".config/photon-image-viewer/settings.json"));
        }
        std::env::var("APPDATA")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(|a| PathBuf::from(a).join("photon-image-viewer/settings.json"))
    }

    /// Reads settings from `path`, returning defaults if missing or malformed.
    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    /// Reads settings from [`AppSettings::default_path`].
    pub fn load_default() -> Self {
        Self::default_path().map_or_else(Self::default, |p| Self::load_from(&p))
    }

    /// Atomically writes settings JSON to `path`, creating parent directories when needed.
    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .map_err(|e| EngineError::Failed(format!("failed to create config dir `{}`: {e}", parent.display())))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| EngineError::Failed(format!("failed to serialize settings: {e}")))?;
        fs::write(path, format!("{json}\n"))
            .map_err(|e| EngineError::Failed(format!("failed to write `{}`: {e}", path.display())))?;
        Ok(())
    }
}

/// Session slot holding active settings and optional disk storage path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsSlot {
    pub settings: AppSettings,
    pub storage_path: Option<PathBuf>,
}

/// Loads persisted settings from `path` into an initialized [`Session`] and enables saving on update.
pub fn attach_storage(session: &mut Session, path: Option<PathBuf>) -> Result<()> {
    let loaded = path.as_deref().map_or_else(AppSettings::default, AppSettings::load_from);
    {
        let slot = session.slot_mut::<SettingsSlot>()?;
        slot.settings = loaded.clone();
        slot.storage_path = path;
    }
    if let Ok(ui) = session.slot_mut::<UiState>() {
        ui.theme = loaded.theme;
        ui.appearance = loaded.appearance;
        ui.locale = loaded.locale;
        ui.auto_hide_toolbar = loaded.auto_hide_toolbar;
        ui.show_viewer_controls = loaded.show_viewer_controls;
        ui.show_status_bar = loaded.show_status_bar;
        ui.anti_aliasing = loaded.anti_aliasing;
        ui.preview_filter = loaded.effective_preview_filter();
        ui.ocr_translate_enabled = loaded.ocr_translate_enabled;
        ui.bump_revision();
    }
    Ok(())
}

pub(crate) fn persist_if_attached(session: &Session) -> Result<()> {
    let slot = session.slot::<SettingsSlot>()?;
    if let Some(path) = &slot.storage_path {
        slot.settings.save_to(path)?;
    }
    Ok(())
}

pub fn settings_table() -> Table {
    ("engine-settings", || {
        vec![
            CommandSpec {
                id: "settings.get",
                label: "Get Settings",
                summary: "Return persisted theme, appearance, startup fit, and locale settings",
                params_schema: json!({ "type": "object" }),
                enabled: always_enabled,
                run: cmd_settings_get,
                journal: false,
                undoable: false,
            },
            CommandSpec {
                id: "settings.open",
                label: "Open Settings",
                summary: "Open the unified Settings dialog (startup fit, theme, appearance, language)",
                params_schema: json!({ "type": "object" }),
                enabled: always_enabled,
                run: cmd_settings_open,
                journal: true,
                undoable: false,
            },
            CommandSpec {
                id: "settings.apply",
                label: "Apply Settings",
                summary: "Apply and persist startup fit, theme, appearance, and locale settings",
                params_schema: json!({
                    "type": "object",
                    "properties": {
                        "startup_fit": { "type": "string", "enum": ["auto_fit", "fixed_size", "maximized"] },
                        "theme": { "type": "string", "enum": ["system", "dark", "light", "high_contrast"] },
                        "ui_font": { "type": "string", "enum": ["noto_sans", "adwaita_sans", "noto_serif"] },
                        "font_size": { "type": "string", "enum": ["small", "medium", "large"] },
                        "icon_size": { "type": "string", "enum": ["compact", "standard", "large"] },
                        "ui_scale": { "type": "string", "enum": ["auto", "scale_85", "scale_100", "scale_125", "scale_150", "scale_175", "scale_200"] },
                        "locale": { "type": "string", "enum": ["en", "vi"] },
                        "auto_hide_toolbar": { "type": "boolean" },
                        "show_viewer_controls": { "type": "boolean" },
                        "show_status_bar": { "type": "boolean" },
                        "anti_aliasing": { "type": "boolean" },
                        "preview_filter": { "type": "string", "enum": ["auto", "bilinear", "nearest", "sharp_bilinear", "bicubic", "lanczos3"] },
                        "external_editor": { "type": "string" }
                    }
                }),
                enabled: always_enabled,
                run: cmd_settings_apply,
                journal: true,
                undoable: false,
            },
            CommandSpec {
                id: "settings.preview",
                label: "Preview Settings",
                summary: "Live-preview theme, appearance, and locale changes while Settings dialog is open",
                params_schema: json!({
                    "type": "object",
                    "properties": {
                        "theme": { "type": "string", "enum": ["system", "dark", "light", "high_contrast"] },
                        "ui_font": { "type": "string", "enum": ["noto_sans", "adwaita_sans", "noto_serif"] },
                        "font_size": { "type": "string", "enum": ["small", "medium", "large"] },
                        "icon_size": { "type": "string", "enum": ["compact", "standard", "large"] },
                        "ui_scale": { "type": "string", "enum": ["auto", "scale_85", "scale_100", "scale_125", "scale_150", "scale_175", "scale_200"] },
                        "locale": { "type": "string", "enum": ["en", "vi"] },
                        "auto_hide_toolbar": { "type": "boolean" },
                        "show_viewer_controls": { "type": "boolean" },
                        "show_status_bar": { "type": "boolean" },
                        "anti_aliasing": { "type": "boolean" },
                        "preview_filter": { "type": "string", "enum": ["auto", "bilinear", "nearest", "sharp_bilinear", "bicubic", "lanczos3"] },
                        "external_editor": { "type": "string" }
                    }
                }),
                enabled: always_enabled,
                run: cmd_settings_preview,
                journal: false,
                undoable: false,
            },
            CommandSpec {
                id: "settings.cancel",
                label: "Restore Settings Preview",
                summary: "Restore UI theme and locale back to persisted settings",
                params_schema: json!({ "type": "object" }),
                enabled: always_enabled,
                run: cmd_settings_cancel,
                journal: false,
                undoable: false,
            },
            CommandSpec {
                id: "settings.autoHideToolbar.toggle",
                label: "Toggle Auto-hide Toolbars",
                summary: "Toggle web-style auto-hide mode for top and bottom toolbars",
                params_schema: json!({ "type": "object" }),
                enabled: always_enabled,
                run: cmd_toggle_auto_hide_toolbar,
                journal: true,
                undoable: false,
            },
            CommandSpec {
                id: "settings.antiAliasing.toggle",
                label: "Toggle Anti-Aliasing",
                summary: "Toggle linear image anti-aliasing vs nearest-neighbor pixel sampling",
                params_schema: json!({ "type": "object" }),
                enabled: always_enabled,
                run: cmd_toggle_anti_aliasing,
                journal: true,
                undoable: false,
            },
        ]
    })
}

fn cmd_settings_get(s: &mut Session, _: &Value) -> Result<Value> {
    let slot = s.slot::<SettingsSlot>()?;
    Ok(json!({
        "settings": slot.settings,
        "storage_path": slot.storage_path,
    }))
}

fn cmd_settings_open(s: &mut Session, _: &Value) -> Result<Value> {
    let settings = {
        let slot = s.slot::<SettingsSlot>()?;
        let ui = s.slot::<UiState>()?;
        snapshot_settings(slot, ui)
    };
    let defaults = AppSettings::default();
    let (field_specs, general_keys, appearance_keys, ocr_keys, fields, reset_fields) = {
        let ui = s.slot::<UiState>()?;
        let tr = |key: &str| ui.tr(key);
        build_settings_dialog_schema(&settings, &defaults, &tr)
    };
    let tabs = vec![
        DialogTabSpec {
            id: "general".to_string(),
            label: "General".to_string(),
            label_key: Some("ui.settings.tab.general".to_string()),
            fields: general_keys,
        },
        DialogTabSpec {
            id: "appearance".to_string(),
            label: "Appearance".to_string(),
            label_key: Some("ui.settings.tab.appearance".to_string()),
            fields: appearance_keys,
        },
        DialogTabSpec {
            id: "ocr_translate".to_string(),
            label: "OCR & Translate".to_string(),
            label_key: Some("ui.settings.tab.ocr_translate".to_string()),
            fields: ocr_keys,
        },
        DialogTabSpec {
            id: "debug".to_string(),
            label: "Debug".to_string(),
            label_key: Some("ui.settings.tab.debug".to_string()),
            fields: vec!["debug_ime_input".to_string()],
        },
    ];

    let buttons = vec![
        DialogButton {
            id: "reset".to_string(),
            label: "Reset".to_string(),
            label_key: Some("ui.button.reset".to_string()),
            command_id: "ui.dialog.reset".to_string(),
            params: Value::Null,
            use_dialog_fields: false,
            close_on_success: false,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Left,
        },
        DialogButton {
            id: "confirm".to_string(),
            label: "OK".to_string(),
            label_key: Some("ui.button.ok".to_string()),
            command_id: "settings.apply".to_string(),
            params: Value::Null,
            use_dialog_fields: true,
            close_on_success: true,
            variant: ButtonVariant::Primary,
            slot: DialogButtonSlot::Right,
        },
        DialogButton {
            id: "cancel".to_string(),
            label: "Cancel".to_string(),
            label_key: Some("ui.button.cancel".to_string()),
            command_id: "ui.dialog.cancel".to_string(),
            params: Value::Null,
            use_dialog_fields: false,
            close_on_success: false,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Right,
        },
    ];

    let out = s.execute(CommandInvocation::new(
        "ui.dialog.open",
        json!({
            "kind": "app_settings",
            "title": "Settings",
            "title_key": "ui.settings.title",
            "confirm_command": "settings.apply",
            "fields": fields,
            "reset_fields": reset_fields,
            "field_specs": field_specs,
            "tabs": tabs,
            "tab_placement": "left",
            "preferred_width": 760.0,
            "active_tab": "general",
            "show_live_preview": true,
            "live_preview": true,
            "preview_command": "settings.preview",
            "cancel_command": "settings.cancel",
            "buttons": buttons,
        }),
    ))?;
    Ok(out.data)
}

type SettingsDialogSchema =
    (Vec<DialogFieldSpec>, Vec<String>, Vec<String>, Vec<String>, BTreeMap<String, Value>, BTreeMap<String, Value>);

fn appearance_field_specs(
    settings: &AppSettings,
    defaults: &AppSettings,
    tr: &dyn Fn(&str) -> String,
    fields: &mut BTreeMap<String, Value>,
    reset_fields: &mut BTreeMap<String, Value>,
) -> (Vec<DialogFieldSpec>, Vec<String>) {
    let font_choices = UiFontFamily::ALL
        .iter()
        .map(|f| DialogChoice { value: f.as_str().to_string(), label: tr(f.label_key()) })
        .collect();
    let font_size_choices = UiFontSize::ALL
        .iter()
        .map(|s| DialogChoice { value: s.as_str().to_string(), label: tr(s.label_key()) })
        .collect();
    let icon_size_choices = UiIconSize::ALL
        .iter()
        .map(|s| DialogChoice { value: s.as_str().to_string(), label: tr(s.label_key()) })
        .collect();
    let scale_choices = UiScalePreference::ALL
        .iter()
        .map(|s| DialogChoice { value: s.as_str().to_string(), label: tr(s.label_key()) })
        .collect();
    let theme_choices = vec![
        DialogChoice { value: "system".to_string(), label: "ui.theme.system".to_string() },
        DialogChoice { value: "dark".to_string(), label: "ui.theme.dark".to_string() },
        DialogChoice { value: "light".to_string(), label: "ui.theme.light".to_string() },
        DialogChoice { value: "high_contrast".to_string(), label: "ui.theme.high_contrast".to_string() },
    ];
    let specs = vec![
        DialogFieldSpec {
            key: "theme".to_string(),
            label: "Theme".to_string(),
            label_key: Some("ui.settings.theme".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: theme_choices },
            disabled: false,
        },
        DialogFieldSpec {
            key: "ui_font".to_string(),
            label: "Font Family".to_string(),
            label_key: Some("ui.settings.font".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: font_choices },
            disabled: false,
        },
        DialogFieldSpec {
            key: "font_size".to_string(),
            label: "Font Size".to_string(),
            label_key: Some("ui.settings.font_size".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: font_size_choices },
            disabled: false,
        },
        DialogFieldSpec {
            key: "icon_size".to_string(),
            label: "Icon Size".to_string(),
            label_key: Some("ui.settings.icon_size".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: icon_size_choices },
            disabled: false,
        },
        DialogFieldSpec {
            key: "ui_scale".to_string(),
            label: "UI Scale".to_string(),
            label_key: Some("ui.settings.ui_scale".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: scale_choices },
            disabled: false,
        },
    ];
    let keys = vec![
        "theme".to_string(),
        "ui_font".to_string(),
        "font_size".to_string(),
        "icon_size".to_string(),
        "ui_scale".to_string(),
    ];
    fields.insert("theme".to_string(), serde_json::to_value(settings.theme).unwrap_or(json!("system")));
    fields.insert("ui_font".to_string(), json!(settings.appearance.font_family.as_str()));
    fields.insert("font_size".to_string(), json!(settings.appearance.font_size.as_str()));
    fields.insert("icon_size".to_string(), json!(settings.appearance.icon_size.as_str()));
    fields.insert("ui_scale".to_string(), json!(settings.appearance.ui_scale.as_str()));
    reset_fields.insert("theme".to_string(), serde_json::to_value(defaults.theme).unwrap_or(json!("system")));
    reset_fields.insert("ui_font".to_string(), json!(defaults.appearance.font_family.as_str()));
    reset_fields.insert("font_size".to_string(), json!(defaults.appearance.font_size.as_str()));
    reset_fields.insert("icon_size".to_string(), json!(defaults.appearance.icon_size.as_str()));
    reset_fields.insert("ui_scale".to_string(), json!(defaults.appearance.ui_scale.as_str()));
    (specs, keys)
}

fn build_settings_dialog_schema(
    settings: &AppSettings,
    defaults: &AppSettings,
    tr: &dyn Fn(&str) -> String,
) -> SettingsDialogSchema {
    let mut field_specs = Vec::new();
    let mut general_keys = Vec::new();
    let mut fields = BTreeMap::new();
    let mut reset_fields = BTreeMap::new();

    let startup_fit_choices = StartupWindowFit::ALL_IDS
        .iter()
        .map(|id| DialogChoice { value: (*id).to_string(), label: format!("ui.settings.startup_fit.{id}") })
        .collect();
    field_specs.push(DialogFieldSpec {
        key: "startup_fit".to_string(),
        label: "Startup Window".to_string(),
        label_key: Some("ui.settings.startup_fit".to_string()),
        kind: DialogFieldKind::LocalizedSelect { options: startup_fit_choices },
        disabled: false,
    });
    general_keys.push("startup_fit".to_string());
    fields.insert("startup_fit".to_string(), json!(settings.startup_fit.as_str()));
    reset_fields.insert("startup_fit".to_string(), json!(defaults.startup_fit.as_str()));

    let locale_choices = Locale::ALL
        .iter()
        .map(|l| DialogChoice { value: l.code().to_string(), label: format!("ui.settings.locale.{}", l.code()) })
        .collect();
    field_specs.push(DialogFieldSpec {
        key: "locale".to_string(),
        label: "Language".to_string(),
        label_key: Some("ui.settings.locale".to_string()),
        kind: DialogFieldKind::LocalizedSelect { options: locale_choices },
        disabled: false,
    });
    general_keys.push("locale".to_string());
    fields.insert("locale".to_string(), json!(settings.locale.code()));
    reset_fields.insert("locale".to_string(), json!(defaults.locale.code()));

    let (appearance_specs, appearance_keys) =
        appearance_field_specs(settings, defaults, tr, &mut fields, &mut reset_fields);
    field_specs.extend(appearance_specs);

    let preview_filter_choices = PreviewFilter::ALL
        .iter()
        .map(|f| DialogChoice { value: f.as_str().to_string(), label: f.label_key().to_string() })
        .collect();
    field_specs.extend([
        DialogFieldSpec {
            key: "preview_filter".to_string(),
            label: "Preview & Zoom Filter".to_string(),
            label_key: Some("ui.settings.preview_filter".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: preview_filter_choices },
            disabled: false,
        },
        DialogFieldSpec {
            key: "auto_hide_toolbar".to_string(),
            label: "Auto-hide Toolbars".to_string(),
            label_key: Some("ui.settings.auto_hide_toolbar".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
        },
        DialogFieldSpec {
            key: "show_viewer_controls".to_string(),
            label: "Show Viewer Controls".to_string(),
            label_key: Some("ui.settings.show_viewer_controls".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
        },
        DialogFieldSpec {
            key: "show_status_bar".to_string(),
            label: "Show Status Bar".to_string(),
            label_key: Some("ui.settings.show_status_bar".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
        },
        DialogFieldSpec {
            key: "external_editor".to_string(),
            label: "External Editor".to_string(),
            label_key: Some("ui.settings.external_editor".to_string()),
            kind: DialogFieldKind::OpenPath,
            disabled: false,
        },
    ]);
    general_keys.extend([
        "preview_filter".to_string(),
        "auto_hide_toolbar".to_string(),
        "show_viewer_controls".to_string(),
        "show_status_bar".to_string(),
        "external_editor".to_string(),
    ]);
    fields.insert("preview_filter".to_string(), json!(settings.effective_preview_filter().as_str()));
    fields.insert("auto_hide_toolbar".to_string(), json!(settings.auto_hide_toolbar));
    fields.insert("show_viewer_controls".to_string(), json!(settings.show_viewer_controls));
    fields.insert("show_status_bar".to_string(), json!(settings.show_status_bar));
    fields.insert("external_editor".to_string(), json!(settings.external_editor));
    reset_fields.insert("preview_filter".to_string(), json!(defaults.effective_preview_filter().as_str()));
    reset_fields.insert("auto_hide_toolbar".to_string(), json!(defaults.auto_hide_toolbar));
    reset_fields.insert("show_viewer_controls".to_string(), json!(defaults.show_viewer_controls));
    reset_fields.insert("show_status_bar".to_string(), json!(defaults.show_status_bar));
    reset_fields.insert("external_editor".to_string(), json!(defaults.external_editor));

    let (ocr_specs, ocr_keys) = ocr_field_specs(settings, defaults, &mut fields, &mut reset_fields);
    field_specs.extend(ocr_specs);

    field_specs.push(DialogFieldSpec {
        key: "debug_ime_input".to_string(),
        label: "IME Input Test".to_string(),
        label_key: Some("ui.settings.debug.ime_input".to_string()),
        kind: DialogFieldKind::Text,
        disabled: false,
    });
    fields.insert("debug_ime_input".to_string(), json!(""));
    reset_fields.insert("debug_ime_input".to_string(), json!(""));

    (field_specs, general_keys, appearance_keys, ocr_keys, fields, reset_fields)
}

fn ocr_field_specs(
    settings: &AppSettings,
    defaults: &AppSettings,
    fields: &mut BTreeMap<String, Value>,
    reset_fields: &mut BTreeMap<String, Value>,
) -> (Vec<DialogFieldSpec>, Vec<String>) {
    let engine_choices = OcrEnginePref::ALL
        .iter()
        .map(|e| DialogChoice { value: e.as_str().to_string(), label: e.label_key().to_string() })
        .collect();
    let src_choices = ["eng", "jpn", "jpn_vert", "vie", "chi_sim", "kor"]
        .iter()
        .map(|c| DialogChoice { value: (*c).to_string(), label: format!("ui.settings.ocr.lang.{c}") })
        .collect();
    let tgt_choices = ["vi", "en", "ja", "zh-CN", "ko"]
        .iter()
        .map(|c| DialogChoice { value: (*c).to_string(), label: format!("ui.settings.ocr.target.{c}") })
        .collect();
    let specs = vec![
        DialogFieldSpec {
            key: "ocr_translate_enabled".to_string(),
            label: "Enable OCR & Translate".to_string(),
            label_key: Some("ui.settings.ocr.enable".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
        },
        DialogFieldSpec {
            key: "ocr_default_engine".to_string(),
            label: "Default OCR Engine".to_string(),
            label_key: Some("ui.settings.ocr.engine".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: engine_choices },
            disabled: false,
        },
        DialogFieldSpec {
            key: "ocr_source_lang".to_string(),
            label: "Source Language".to_string(),
            label_key: Some("ui.settings.ocr.source_lang".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: src_choices },
            disabled: false,
        },
        DialogFieldSpec {
            key: "ocr_target_lang".to_string(),
            label: "Target Language".to_string(),
            label_key: Some("ui.settings.ocr.target_lang".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: tgt_choices },
            disabled: false,
        },
        DialogFieldSpec {
            key: "ai_auto_unload_secs".to_string(),
            label: "AI Idle Unload (sec, 0=keep)".to_string(),
            label_key: Some("ui.settings.ocr.auto_unload".to_string()),
            kind: DialogFieldKind::Number { min: 0.0, max: 600.0, step: 30.0 },
            disabled: false,
        },
    ];
    let keys = vec![
        "ocr_translate_enabled".to_string(),
        "ocr_default_engine".to_string(),
        "ocr_source_lang".to_string(),
        "ocr_target_lang".to_string(),
        "ai_auto_unload_secs".to_string(),
    ];
    fields.insert("ocr_translate_enabled".to_string(), json!(settings.ocr_translate_enabled));
    fields.insert("ocr_default_engine".to_string(), json!(settings.ocr_default_engine.as_str()));
    fields.insert("ocr_source_lang".to_string(), json!(settings.ocr_source_lang));
    fields.insert("ocr_target_lang".to_string(), json!(settings.ocr_target_lang));
    fields.insert("ai_auto_unload_secs".to_string(), json!(settings.ai_auto_unload_secs));
    reset_fields.insert("ocr_translate_enabled".to_string(), json!(defaults.ocr_translate_enabled));
    reset_fields.insert("ocr_default_engine".to_string(), json!(defaults.ocr_default_engine.as_str()));
    reset_fields.insert("ocr_source_lang".to_string(), json!(defaults.ocr_source_lang));
    reset_fields.insert("ocr_target_lang".to_string(), json!(defaults.ocr_target_lang));
    reset_fields.insert("ai_auto_unload_secs".to_string(), json!(defaults.ai_auto_unload_secs));
    (specs, keys)
}

fn snapshot_settings(slot: &SettingsSlot, ui: &UiState) -> AppSettings {
    let mut settings = slot.settings.clone();
    settings.theme = ui.theme;
    settings.appearance = ui.appearance;
    settings.locale = ui.locale;
    settings.auto_hide_toolbar = ui.auto_hide_toolbar;
    settings.show_viewer_controls = ui.show_viewer_controls;
    settings.show_status_bar = ui.show_status_bar;
    settings.anti_aliasing = ui.anti_aliasing;
    settings.preview_filter = Some(ui.preview_filter);
    settings.ocr_translate_enabled = ui.ocr_translate_enabled;
    settings
}

fn apply_filter_params(ui: &mut UiState, preview_filter: Option<&str>, anti_aliasing: Option<bool>) -> Result<()> {
    if let Some(raw) = preview_filter {
        let parsed = PreviewFilter::from_id(raw).ok_or_else(|| EngineError::InvalidParams {
            command: "settings.apply".to_string(),
            message: format!("unknown preview_filter `{raw}`"),
        })?;
        ui.preview_filter = parsed;
        ui.anti_aliasing = parsed != PreviewFilter::Nearest;
    } else if let Some(v) = anti_aliasing {
        ui.anti_aliasing = v;
        ui.preview_filter = if v { PreviewFilter::Bilinear } else { PreviewFilter::Nearest };
    }
    Ok(())
}

fn cmd_settings_apply(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        startup_fit: Option<String>,
        theme: Option<UiThemeMode>,
        ui_font: Option<String>,
        font_size: Option<String>,
        icon_size: Option<String>,
        ui_scale: Option<String>,
        locale: Option<Locale>,
        auto_hide_toolbar: Option<bool>,
        show_viewer_controls: Option<bool>,
        show_status_bar: Option<bool>,
        anti_aliasing: Option<bool>,
        preview_filter: Option<String>,
        ocr_translate_enabled: Option<bool>,
        ocr_default_engine: Option<String>,
        ocr_source_lang: Option<String>,
        ocr_target_lang: Option<String>,
        ai_auto_unload_secs: Option<f64>,
        external_editor: Option<String>,
    }
    let p: P = parse_params("settings.apply", params)?;

    let prev_startup_fit = s.slot::<SettingsSlot>()?.settings.startup_fit;
    let next_startup_fit = match p.startup_fit {
        Some(raw) => StartupWindowFit::from_id(&raw).ok_or_else(|| EngineError::InvalidParams {
            command: "settings.apply".to_string(),
            message: format!("unknown startup_fit `{raw}`"),
        })?,
        None => prev_startup_fit,
    };

    let (next_theme, next_appearance, next_locale, auto_hide_tb, show_vc, show_sb, anti_aliasing, preview_filter) = {
        let ui = s.slot_mut::<UiState>()?;
        if let Some(t) = p.theme {
            ui.theme = t;
        }
        if let Some(raw) = p.ui_font.as_deref().and_then(UiFontFamily::from_id) {
            ui.appearance.font_family = raw;
        }
        if let Some(raw) = p.font_size.as_deref().and_then(UiFontSize::from_id) {
            ui.appearance.font_size = raw;
        }
        if let Some(raw) = p.icon_size.as_deref().and_then(UiIconSize::from_id) {
            ui.appearance.icon_size = raw;
        }
        if let Some(raw) = p.ui_scale.as_deref().and_then(UiScalePreference::from_id) {
            ui.appearance.ui_scale = raw;
        }
        if let Some(l) = p.locale {
            ui.locale = l;
        }
        if let Some(v) = p.auto_hide_toolbar {
            ui.auto_hide_toolbar = v;
        }
        if let Some(v) = p.show_viewer_controls {
            ui.show_viewer_controls = v;
        }
        if let Some(v) = p.show_status_bar {
            ui.show_status_bar = v;
        }
        apply_filter_params(ui, p.preview_filter.as_deref(), p.anti_aliasing)?;
        if let Some(v) = p.ocr_translate_enabled {
            ui.ocr_translate_enabled = v;
        }
        ui.bump_revision();
        (
            ui.theme,
            ui.appearance,
            ui.locale,
            ui.auto_hide_toolbar,
            ui.show_viewer_controls,
            ui.show_status_bar,
            ui.anti_aliasing,
            ui.preview_filter,
        )
    };

    {
        let slot = s.slot_mut::<SettingsSlot>()?;
        slot.settings.startup_fit = next_startup_fit;
        slot.settings.theme = next_theme;
        slot.settings.appearance = next_appearance;
        slot.settings.locale = next_locale;
        slot.settings.auto_hide_toolbar = auto_hide_tb;
        slot.settings.show_viewer_controls = show_vc;
        slot.settings.show_status_bar = show_sb;
        slot.settings.anti_aliasing = anti_aliasing;
        slot.settings.preview_filter = Some(preview_filter);
        if let Some(v) = p.ocr_translate_enabled {
            slot.settings.ocr_translate_enabled = v;
        }
        if let Some(raw) = p.ocr_default_engine.as_deref().and_then(OcrEnginePref::from_id) {
            slot.settings.ocr_default_engine = raw;
        }
        if let Some(src) = p.ocr_source_lang.filter(|s| !s.trim().is_empty()) {
            slot.settings.ocr_source_lang = src;
        }
        if let Some(tgt) = p.ocr_target_lang.filter(|s| !s.trim().is_empty()) {
            slot.settings.ocr_target_lang = tgt;
        }
        if let Some(secs) = p.ai_auto_unload_secs {
            slot.settings.ai_auto_unload_secs = secs.round().clamp(0.0, 600.0) as u32;
        }
        if let Some(editor) = p.external_editor {
            slot.settings.external_editor = editor.trim().to_string();
        }
    }
    persist_if_attached(s)?;

    let notice_msg = s.slot::<UiState>()?.tr("ui.settings.saved");
    let _ = s.execute(CommandInvocation::new("ui.notice.push", json!({ "message": notice_msg })));

    let slot = s.slot::<SettingsSlot>()?;
    Ok(json!({
        "settings": slot.settings,
    }))
}

fn cmd_settings_preview(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        theme: Option<UiThemeMode>,
        ui_font: Option<String>,
        font_size: Option<String>,
        icon_size: Option<String>,
        ui_scale: Option<String>,
        locale: Option<Locale>,
        auto_hide_toolbar: Option<bool>,
        show_viewer_controls: Option<bool>,
        show_status_bar: Option<bool>,
        anti_aliasing: Option<bool>,
        preview_filter: Option<String>,
        ocr_translate_enabled: Option<bool>,
    }
    let p: P = parse_params("settings.preview", params)?;
    let ui = s.slot_mut::<UiState>()?;
    if let Some(t) = p.theme {
        ui.theme = t;
    }
    if let Some(raw) = p.ui_font.as_deref().and_then(UiFontFamily::from_id) {
        ui.appearance.font_family = raw;
    }
    if let Some(raw) = p.font_size.as_deref().and_then(UiFontSize::from_id) {
        ui.appearance.font_size = raw;
    }
    if let Some(raw) = p.icon_size.as_deref().and_then(UiIconSize::from_id) {
        ui.appearance.icon_size = raw;
    }
    if let Some(raw) = p.ui_scale.as_deref().and_then(UiScalePreference::from_id) {
        ui.appearance.ui_scale = raw;
    }
    if let Some(l) = p.locale {
        ui.locale = l;
    }
    if let Some(v) = p.auto_hide_toolbar {
        ui.auto_hide_toolbar = v;
    }
    if let Some(v) = p.show_viewer_controls {
        ui.show_viewer_controls = v;
    }
    if let Some(v) = p.show_status_bar {
        ui.show_status_bar = v;
    }
    if let Some(raw) = p.preview_filter.as_deref() {
        if let Some(parsed) = PreviewFilter::from_id(raw) {
            ui.preview_filter = parsed;
            ui.anti_aliasing = parsed != PreviewFilter::Nearest;
        }
    } else if let Some(v) = p.anti_aliasing {
        ui.anti_aliasing = v;
        ui.preview_filter = if v { PreviewFilter::Bilinear } else { PreviewFilter::Nearest };
    }
    if let Some(v) = p.ocr_translate_enabled {
        ui.ocr_translate_enabled = v;
    }
    ui.bump_revision();
    Ok(json!({ "theme": ui.theme, "locale": ui.locale, "revision": ui.revision }))
}

fn cmd_settings_cancel(s: &mut Session, _: &Value) -> Result<Value> {
    let saved = s.slot::<SettingsSlot>()?.settings.clone();
    let ui = s.slot_mut::<UiState>()?;
    ui.theme = saved.theme;
    ui.appearance = saved.appearance;
    ui.locale = saved.locale;
    ui.auto_hide_toolbar = saved.auto_hide_toolbar;
    ui.show_viewer_controls = saved.show_viewer_controls;
    ui.show_status_bar = saved.show_status_bar;
    ui.anti_aliasing = saved.anti_aliasing;
    ui.preview_filter = saved.effective_preview_filter();
    ui.ocr_translate_enabled = saved.ocr_translate_enabled;
    ui.bump_revision();
    Ok(json!({ "restored": true, "theme": ui.theme, "locale": ui.locale }))
}

fn cmd_toggle_auto_hide_toolbar(s: &mut Session, _: &Value) -> Result<Value> {
    let next = {
        let ui = s.slot_mut::<UiState>()?;
        ui.auto_hide_toolbar = !ui.auto_hide_toolbar;
        ui.bump_revision();
        ui.auto_hide_toolbar
    };
    {
        let slot = s.slot_mut::<SettingsSlot>()?;
        slot.settings.auto_hide_toolbar = next;
    }
    let _ = persist_if_attached(s);
    Ok(json!({ "auto_hide_toolbar": next }))
}

fn cmd_toggle_anti_aliasing(s: &mut Session, _: &Value) -> Result<Value> {
    let (next, filter) = {
        let ui = s.slot_mut::<UiState>()?;
        ui.anti_aliasing = !ui.anti_aliasing;
        ui.preview_filter = if ui.anti_aliasing { PreviewFilter::Bilinear } else { PreviewFilter::Nearest };
        ui.bump_revision();
        (ui.anti_aliasing, ui.preview_filter)
    };
    {
        let slot = s.slot_mut::<SettingsSlot>()?;
        slot.settings.anti_aliasing = next;
        slot.settings.preview_filter = Some(filter);
    }
    let _ = persist_if_attached(s);
    Ok(json!({ "anti_aliasing": next, "preview_filter": filter.as_str() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_preserves_all_fields() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("photon_image_viewer_settings_test_{}", std::process::id()));
        let path = dir.join("settings.json");

        let cfg = AppSettings {
            startup_fit: StartupWindowFit::AutoFit,
            theme: UiThemeMode::Light,
            appearance: UiAppearance {
                font_family: UiFontFamily::AdwaitaSans,
                font_size: UiFontSize::Large,
                icon_size: UiIconSize::Compact,
                ui_scale: UiScalePreference::Scale125,
            },
            locale: Locale::Vi,
            auto_hide_toolbar: false,
            show_viewer_controls: true,
            show_status_bar: false,
            anti_aliasing: false,
            preview_filter: Some(PreviewFilter::Nearest),
            ocr_translate_enabled: true,
            ocr_default_engine: OcrEnginePref::MangaOcr,
            ocr_source_lang: "jpn_vert".to_string(),
            ocr_target_lang: "vi".to_string(),
            ai_auto_unload_secs: 180,
            external_editor: "/usr/bin/gimp".to_string(),
        };
        cfg.save_to(&path)?;
        let loaded = AppSettings::load_from(&path);
        assert_eq!(loaded, cfg);
        assert!(!AppSettings::default().show_status_bar);
        assert!(AppSettings::default().anti_aliasing);
        assert_eq!(AppSettings::default().effective_preview_filter(), PreviewFilter::Auto);

        // Legacy settings.json without `preview_filter` derives from `anti_aliasing`.
        let legacy: AppSettings = serde_json::from_str(r#"{"anti_aliasing":false}"#)?;
        assert_eq!(legacy.effective_preview_filter(), PreviewFilter::Nearest);
        let legacy_on: AppSettings = serde_json::from_str(r#"{"anti_aliasing":true}"#)?;
        assert_eq!(legacy_on.effective_preview_filter(), PreviewFilter::Bilinear);

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
