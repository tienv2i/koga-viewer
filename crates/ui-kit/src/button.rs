//! Shared button models, sizing metrics, and state color resolution (`L4`, zero GUI).

use photon_image_viewer_engine_ui::{ButtonVariant, ControlStatus, DesignTokens, IconId, Rgba8, UiThemeMode};

/// Standardized button density presets shared between `ui-iced` and `ui-egui`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    #[default]
    Compact,
    Standard,
    Icon,
}

impl ButtonSize {
    pub const fn padding(self) -> [f32; 2] {
        match self {
            Self::Compact => [10.0, 5.0],
            Self::Standard => [14.0, 6.0],
            Self::Icon => [6.0, 4.0],
        }
    }

    pub const fn font_size(self, tokens: &DesignTokens) -> f32 {
        match self {
            Self::Compact | Self::Icon => tokens.font_size_sm,
            Self::Standard => tokens.font_size_md,
        }
    }

    pub const fn min_height(self) -> f32 {
        match self {
            Self::Compact | Self::Icon => 28.0,
            Self::Standard => 32.0,
        }
    }
}

/// Position of a button inside a seamless horizontal segmented toggle `[A | B | C]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentEdge {
    Single,
    First,
    Middle,
    Last,
}

impl SegmentEdge {
    /// Returns `[top_left, top_right, bottom_right, bottom_left]` radii for seamless joined borders.
    pub const fn corners(self, r: f32) -> [f32; 4] {
        match self {
            Self::Single => [r, r, r, r],
            Self::First => [r, 0.0, 0.0, r],
            Self::Middle => [0.0, 0.0, 0.0, 0.0],
            Self::Last => [0.0, r, r, 0.0],
        }
    }
}

pub const fn segment_edge(index: usize, count: usize) -> SegmentEdge {
    if count <= 1 {
        SegmentEdge::Single
    } else if index == 0 {
        SegmentEdge::First
    } else if index + 1 >= count {
        SegmentEdge::Last
    } else {
        SegmentEdge::Middle
    }
}

/// Standardized pill `[on/off]` switch geometry shared across UI adapters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToggleSwitchMetrics {
    pub track_width: f32,
    pub track_height: f32,
    pub knob_radius: f32,
    pub gap: f32,
}

impl Default for ToggleSwitchMetrics {
    fn default() -> Self {
        Self { track_width: 34.0, track_height: 18.0, knob_radius: 6.5, gap: 8.0 }
    }
}

impl ToggleSwitchMetrics {
    pub const fn default_label(checked: bool) -> &'static str {
        if checked { "ON" } else { "OFF" }
    }
}

/// Interactive visual state of a button widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonInteractState {
    Normal,
    Hovered,
    Pressed,
    Disabled,
}

/// Resolved RGBA8 colors & geometry for rendering an identical button in any toolkit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonStyle {
    pub background: Rgba8,
    pub text_color: Rgba8,
    pub border_color: Rgba8,
    pub border_width: f32,
    pub radius: f32,
}

/// Toolkit-agnostic button view model built from engine `ControlStatus` or direct spec.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonModel {
    pub id: String,
    pub label: String,
    pub tooltip: Option<String>,
    pub icon: Option<IconId>,
    pub variant: ButtonVariant,
    pub active: bool,
    pub enabled: bool,
}

impl ButtonModel {
    pub fn from_control(status: Option<&ControlStatus>, fallback_id: &str, active: bool) -> Self {
        match status {
            Some(c) => Self {
                id: c.control_id.clone(),
                label: c.label.clone(),
                tooltip: c.tooltip.clone(),
                icon: c.icon,
                variant: c.variant,
                active,
                enabled: c.enabled,
            },
            None => Self {
                id: fallback_id.to_string(),
                label: fallback_id.to_string(),
                tooltip: None,
                icon: None,
                variant: ButtonVariant::Secondary,
                active,
                enabled: false,
            },
        }
    }
}

/// Resolves exact button colors, border, and corner radius identically across `ui-iced` and `ui-egui`.
///
/// Strictly separates `Primary`/`Secondary`/`Danger` dialog buttons from `Ghost`-first toolbar/chrome
/// controls: `Ghost` never draws idle or disabled boxes/borders and uses calm `surface_hover` /
/// `surface_selected` tints instead of popping blue borders.
pub const fn resolve_button_style(
    tokens: &DesignTokens,
    variant: ButtonVariant,
    active: bool,
    state: ButtonInteractState,
) -> ButtonStyle {
    let base_bg = match variant {
        ButtonVariant::Primary => tokens.accent,
        ButtonVariant::Danger => tokens.danger,
        ButtonVariant::Secondary => {
            if active {
                tokens.surface_selected
            } else {
                tokens.surface_alt
            }
        }
        ButtonVariant::Ghost => {
            if active {
                tokens.surface_selected
            } else {
                Rgba8::rgba(0, 0, 0, 0)
            }
        }
    };
    let text_active = match variant {
        ButtonVariant::Primary if matches!(tokens.mode, UiThemeMode::HighContrast) => Rgba8::rgb(0, 0, 0),
        ButtonVariant::Primary | ButtonVariant::Danger => Rgba8::rgb(255, 255, 255),
        ButtonVariant::Secondary | ButtonVariant::Ghost => tokens.text,
    };
    let base_border = match variant {
        ButtonVariant::Primary => tokens.accent,
        ButtonVariant::Danger => tokens.danger,
        ButtonVariant::Ghost => Rgba8::rgba(0, 0, 0, 0),
        ButtonVariant::Secondary => {
            if active {
                tokens.accent
            } else {
                tokens.border
            }
        }
    };
    let bw = match variant {
        ButtonVariant::Ghost => 0.0,
        _ => tokens.border_width,
    };

    match state {
        ButtonInteractState::Disabled => match variant {
            ButtonVariant::Ghost => ButtonStyle {
                background: Rgba8::rgba(0, 0, 0, 0),
                text_color: rgba_with_alpha(tokens.text_muted, 115),
                border_color: Rgba8::rgba(0, 0, 0, 0),
                border_width: 0.0,
                radius: tokens.radius_sm,
            },
            _ => ButtonStyle {
                background: rgba_with_alpha(tokens.surface_alt, 100),
                text_color: rgba_with_alpha(tokens.text_muted, 145),
                border_color: rgba_with_alpha(tokens.border, 95),
                border_width: tokens.border_width,
                radius: tokens.radius_sm,
            },
        },
        ButtonInteractState::Normal => ButtonStyle {
            background: base_bg,
            text_color: text_active,
            border_color: base_border,
            border_width: bw,
            radius: tokens.radius_sm,
        },
        ButtonInteractState::Hovered => {
            let background = match variant {
                ButtonVariant::Ghost => {
                    if active {
                        tokens.surface_selected
                    } else {
                        tokens.surface_hover
                    }
                }
                ButtonVariant::Secondary => {
                    if active {
                        tokens.surface_selected
                    } else {
                        tokens.surface_hover
                    }
                }
                ButtonVariant::Primary | ButtonVariant::Danger => rgba_with_alpha(base_bg, 224),
            };
            let border_color = match variant {
                ButtonVariant::Ghost => Rgba8::rgba(0, 0, 0, 0),
                ButtonVariant::Danger => tokens.danger,
                ButtonVariant::Primary => tokens.accent,
                ButtonVariant::Secondary => {
                    if active {
                        tokens.accent
                    } else {
                        tokens.border
                    }
                }
            };
            ButtonStyle {
                background,
                text_color: text_active,
                border_color,
                border_width: bw,
                radius: tokens.radius_sm,
            }
        }
        ButtonInteractState::Pressed => {
            let pressed_bg = match variant {
                ButtonVariant::Danger => rgba_with_alpha(tokens.danger, 190),
                ButtonVariant::Primary => rgba_with_alpha(tokens.accent, 195),
                ButtonVariant::Ghost | ButtonVariant::Secondary => tokens.surface_selected,
            };
            let pressed_fg = match variant {
                ButtonVariant::Danger => Rgba8::rgb(255, 255, 255),
                ButtonVariant::Primary if matches!(tokens.mode, UiThemeMode::HighContrast) => Rgba8::rgb(0, 0, 0),
                ButtonVariant::Primary => Rgba8::rgb(255, 255, 255),
                ButtonVariant::Ghost | ButtonVariant::Secondary => tokens.text,
            };
            let border_color = match variant {
                ButtonVariant::Ghost => Rgba8::rgba(0, 0, 0, 0),
                ButtonVariant::Danger => tokens.danger,
                ButtonVariant::Primary | ButtonVariant::Secondary => tokens.accent,
            };
            ButtonStyle {
                background: pressed_bg,
                text_color: pressed_fg,
                border_color,
                border_width: bw,
                radius: tokens.radius_sm,
            }
        }
    }
}

const fn rgba_with_alpha(c: Rgba8, alpha: u8) -> Rgba8 {
    Rgba8 { r: c.r, g: c.g, b: c.b, a: alpha }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ghost_buttons_have_zero_border_when_idle_disabled_or_hovered() {
        let tokens = DesignTokens::from_mode(UiThemeMode::Dark);
        for st in [ButtonInteractState::Normal, ButtonInteractState::Hovered, ButtonInteractState::Disabled] {
            let s = resolve_button_style(&tokens, ButtonVariant::Ghost, false, st);
            assert_eq!(s.border_width, 0.0);
            assert_eq!(s.border_color.a, 0);
        }
        let dis = resolve_button_style(&tokens, ButtonVariant::Ghost, false, ButtonInteractState::Disabled);
        assert_eq!(dis.background.a, 0);
        let act = resolve_button_style(&tokens, ButtonVariant::Ghost, true, ButtonInteractState::Normal);
        assert_eq!(act.background, tokens.surface_selected);
        assert_eq!(act.border_width, 0.0);
    }
}
