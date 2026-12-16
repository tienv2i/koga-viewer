//! Toolkit-agnostic design tokens (`L1`, zero GUI) shared across all UI shells.

use serde::{Deserialize, Serialize};

use crate::{UiAppearance, UiFontFamily, UiThemeMode};

/// Pure RGBA8 color value independent of any GUI toolkit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba8 {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

/// Shared visual & layout tokens guaranteeing consistent rendering across `ui-iced` and `ui-egui`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DesignTokens {
    pub mode: UiThemeMode,
    pub background: Rgba8,
    pub surface: Rgba8,
    pub surface_alt: Rgba8,
    pub surface_hover: Rgba8,
    pub surface_selected: Rgba8,
    pub canvas_backdrop: Rgba8,
    pub border: Rgba8,
    pub text: Rgba8,
    pub text_muted: Rgba8,
    pub accent: Rgba8,
    pub danger: Rgba8,
    pub success: Rgba8,
    pub backdrop: Rgba8,
    pub toolbar_padding: [u16; 2],
    pub button_padding: [u16; 2],
    pub button_spacing: f32,
    pub radius_sm: f32,
    pub radius_md: f32,
    pub border_width: f32,
    pub dialog_min_width: f32,
    pub dialog_max_width: f32,
    pub font_family: UiFontFamily,
    pub font_size_sm: f32,
    pub font_size_md: f32,
    pub font_size_lg: f32,
    pub icon_size_sm: f32,
    pub icon_size_md: f32,
    pub icon_size_lg: f32,
}

impl DesignTokens {
    pub fn from_mode(mode: UiThemeMode) -> Self {
        Self::from_appearance(
            mode,
            UiAppearance {
                font_family: UiFontFamily::NotoSans,
                font_size: crate::UiFontSize::Medium,
                icon_size: crate::UiIconSize::Standard,
                ui_scale: crate::UiScalePreference::Auto,
            },
        )
    }

    pub fn from_appearance(mode: UiThemeMode, appearance: UiAppearance) -> Self {
        let resolved = mode.resolve();
        let (font_size_sm, font_size_md, font_size_lg) = appearance.font_size.scale_px();
        let (icon_size_sm, icon_size_md, icon_size_lg) = appearance.icon_size.scale_px();
        let (
            background,
            surface,
            surface_alt,
            surface_hover,
            surface_selected,
            canvas_backdrop,
            border,
            text,
            text_muted,
            accent,
            danger,
            success,
        ) = match resolved {
            UiThemeMode::Dark | UiThemeMode::System => (
                Rgba8::rgb(23, 25, 31),
                Rgba8::rgb(36, 38, 46),
                Rgba8::rgb(48, 53, 64),
                Rgba8::rgb(56, 62, 74),
                Rgba8::rgb(58, 92, 148),
                Rgba8::rgb(19, 21, 26),
                Rgba8::rgb(71, 76, 92),
                Rgba8::rgb(237, 240, 245),
                Rgba8::rgb(163, 173, 191),
                Rgba8::rgb(61, 133, 245),
                Rgba8::rgb(219, 71, 71),
                Rgba8::rgb(56, 184, 115),
            ),
            UiThemeMode::Light => (
                Rgba8::rgb(242, 245, 247),
                Rgba8::rgb(255, 255, 255),
                Rgba8::rgb(232, 237, 242),
                Rgba8::rgb(220, 226, 235),
                Rgba8::rgb(209, 224, 247),
                Rgba8::rgb(218, 222, 229),
                Rgba8::rgb(199, 207, 219),
                Rgba8::rgb(26, 31, 38),
                Rgba8::rgb(107, 117, 133),
                Rgba8::rgb(41, 112, 224),
                Rgba8::rgb(199, 46, 46),
                Rgba8::rgb(31, 143, 87),
            ),
            UiThemeMode::HighContrast => (
                Rgba8::rgb(0, 0, 0),
                Rgba8::rgb(15, 15, 15),
                Rgba8::rgb(31, 31, 31),
                Rgba8::rgb(46, 46, 46),
                Rgba8::rgb(64, 52, 0),
                Rgba8::rgb(0, 0, 0),
                Rgba8::rgb(255, 255, 255),
                Rgba8::rgb(255, 255, 255),
                Rgba8::rgb(217, 217, 217),
                Rgba8::rgb(255, 214, 0),
                Rgba8::rgb(255, 77, 77),
                Rgba8::rgb(51, 242, 128),
            ),
        };
        Self {
            mode,
            background,
            surface,
            surface_alt,
            surface_hover,
            surface_selected,
            canvas_backdrop,
            border,
            text,
            text_muted,
            accent,
            danger,
            success,
            backdrop: Rgba8::rgba(0, 0, 0, 140),
            toolbar_padding: [10, 6],
            button_padding: [10, 5],
            button_spacing: 6.0,
            radius_sm: 5.0,
            radius_md: 8.0,
            border_width: 1.0,
            dialog_min_width: 360.0,
            dialog_max_width: 920.0,
            font_family: appearance.font_family,
            font_size_sm,
            font_size_md,
            font_size_lg,
            icon_size_sm,
            icon_size_md,
            icon_size_lg,
        }
    }

    /// Standard `[horizontal, vertical]` padding for dock panels and recent-file frames.
    pub const fn panel_padding(&self) -> [u16; 2] {
        [8, 6]
    }

    /// Standard `[horizontal, vertical]` padding for single-line text and numeric inputs.
    pub const fn input_padding(&self) -> [u16; 2] {
        [7, 4]
    }

    /// Standard `[horizontal, vertical]` padding for category chips and compact pills.
    pub const fn chip_padding(&self) -> [u16; 2] {
        [9, 4]
    }

    /// Standard `[horizontal, vertical]` padding for clickable list rows and menu items.
    pub const fn row_padding(&self) -> [u16; 2] {
        [8, 4]
    }

    /// Standard vertical/horizontal spacing between control groups inside a panel.
    pub const fn section_gap(&self) -> f32 {
        10.0
    }

    /// Standard horizontal spacing between an inline setting label and its control.
    pub const fn label_gap(&self) -> f32 {
        8.0
    }
}
