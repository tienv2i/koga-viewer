//! Shared UI Appearance preferences (`L1`, zero GUI): font family, font size, icon size, UI scale.

use serde::{Deserialize, Serialize};

/// Embedded UI typeface selectable in Settings → Appearance (0 ms OS font scan).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiFontFamily {
    #[default]
    NotoSans,
    AdwaitaSans,
    NotoSerif,
}

impl UiFontFamily {
    pub const ALL: &'static [Self] = &[Self::NotoSans, Self::AdwaitaSans, Self::NotoSerif];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotoSans => "noto_sans",
            Self::AdwaitaSans => "adwaita_sans",
            Self::NotoSerif => "noto_serif",
        }
    }

    /// Exact font family name inside the bundled `.ttf` file (used by `iced::Font::with_name`).
    pub const fn family_name(self) -> &'static str {
        match self {
            Self::NotoSans => "Noto Sans",
            Self::AdwaitaSans => "Adwaita Sans",
            Self::NotoSerif => "Noto Serif",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::NotoSans => "ui.settings.font.noto_sans",
            Self::AdwaitaSans => "ui.settings.font.adwaita_sans",
            Self::NotoSerif => "ui.settings.font.noto_serif",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "noto_sans" | "noto sans" => Some(Self::NotoSans),
            "adwaita_sans" | "adwaita sans" | "adwaita" => Some(Self::AdwaitaSans),
            "noto_serif" | "noto serif" | "serif" => Some(Self::NotoSerif),
            _ => None,
        }
    }
}

/// Base UI typography size preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiFontSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl UiFontSize {
    pub const ALL: &'static [Self] = &[Self::Small, Self::Medium, Self::Large];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Small => "ui.settings.size.small",
            Self::Medium => "ui.settings.size.medium",
            Self::Large => "ui.settings.size.large",
        }
    }

    /// Returns `(sm, md, lg)` font sizes in logical pixels aligned with desktop system fonts.
    pub const fn scale_px(self) -> (f32, f32, f32) {
        match self {
            Self::Small => (12.0, 13.0, 15.0),
            Self::Medium => (13.5, 14.5, 17.0),
            Self::Large => (15.0, 16.5, 19.0),
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "small" => Some(Self::Small),
            "medium" | "default" => Some(Self::Medium),
            "large" => Some(Self::Large),
            _ => None,
        }
    }
}

/// Base UI icon density preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiIconSize {
    Compact,
    #[default]
    Standard,
    Large,
}

impl UiIconSize {
    pub const ALL: &'static [Self] = &[Self::Compact, Self::Standard, Self::Large];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Standard => "standard",
            Self::Large => "large",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Compact => "ui.settings.icon_size.compact",
            Self::Standard => "ui.settings.icon_size.standard",
            Self::Large => "ui.settings.icon_size.large",
        }
    }

    /// Returns `(sm, md, lg)` vector icon sizes in logical pixels.
    pub const fn scale_px(self) -> (f32, f32, f32) {
        match self {
            Self::Compact => (12.0, 14.0, 18.0),
            Self::Standard => (14.0, 16.0, 20.0),
            Self::Large => (16.0, 20.0, 24.0),
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "compact" | "small" => Some(Self::Compact),
            "standard" | "medium" | "default" => Some(Self::Standard),
            "large" => Some(Self::Large),
            _ => None,
        }
    }
}

/// App-level UI scale override layered over the OS compositor DPI scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiScalePreference {
    #[default]
    Auto,
    Scale85,
    Scale100,
    Scale125,
    Scale150,
    Scale175,
    Scale200,
}

impl UiScalePreference {
    pub const ALL: &'static [Self] =
        &[Self::Auto, Self::Scale85, Self::Scale100, Self::Scale125, Self::Scale150, Self::Scale175, Self::Scale200];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Scale85 => "scale_85",
            Self::Scale100 => "scale_100",
            Self::Scale125 => "scale_125",
            Self::Scale150 => "scale_150",
            Self::Scale175 => "scale_175",
            Self::Scale200 => "scale_200",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Auto => "ui.settings.scale.auto",
            Self::Scale85 => "ui.settings.scale.85",
            Self::Scale100 => "ui.settings.scale.100",
            Self::Scale125 => "ui.settings.scale.125",
            Self::Scale150 => "ui.settings.scale.150",
            Self::Scale175 => "ui.settings.scale.175",
            Self::Scale200 => "ui.settings.scale.200",
        }
    }

    /// Returns `Some(multiplier)` when the user explicitly overrode the scale, or `None` for `Auto`.
    pub const fn fixed_multiplier(self) -> Option<f32> {
        match self {
            Self::Auto => None,
            Self::Scale85 => Some(0.85),
            Self::Scale100 => Some(1.0),
            Self::Scale125 => Some(1.25),
            Self::Scale150 => Some(1.5),
            Self::Scale175 => Some(1.75),
            Self::Scale200 => Some(2.0),
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "scale_85" | "85" | "85%" => Some(Self::Scale85),
            "scale_100" | "100" | "100%" => Some(Self::Scale100),
            "scale_125" | "125" | "125%" => Some(Self::Scale125),
            "scale_150" | "150" | "150%" => Some(Self::Scale150),
            "scale_175" | "175" | "175%" => Some(Self::Scale175),
            "scale_200" | "200" | "200%" => Some(Self::Scale200),
            _ => None,
        }
    }
}

/// Combined appearance settings persisted in [`crate::AppSettings`] and mirrored in [`crate::UiState`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiAppearance {
    #[serde(default)]
    pub font_family: UiFontFamily,
    #[serde(default)]
    pub font_size: UiFontSize,
    #[serde(default)]
    pub icon_size: UiIconSize,
    #[serde(default)]
    pub ui_scale: UiScalePreference,
}
