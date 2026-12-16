//! Centralized theme tokens adapted from `engine-ui` `DesignTokens` and `koga-viewer-ui-kit`.

use iced::widget::{button, container, overlay::menu, pick_list, text_editor, text_input, toggler};
use iced::{Border, Color, Font, Shadow, Theme, Vector, border::Radius, theme::Palette};
use koga_viewer_engine_ui::{ButtonVariant, DesignTokens, Rgba8, UiAppearance, UiThemeMode};
use koga_viewer_ui_kit::{ButtonInteractState, DialogMetrics, SegmentEdge, resolve_button_style, resolve_input_style};

pub const fn to_iced_color(c: Rgba8) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a as f32 / 255.0)
}

/// Shared visual tokens mapped from [`DesignTokens`] so all GUI shells stay visually identical.
#[derive(Clone, Copy, Debug)]
pub struct ThemeTokens {
    pub raw: DesignTokens,
    pub mode: UiThemeMode,
    pub background: Color,
    pub surface: Color,
    pub surface_alt: Color,
    pub border: Color,
    pub text: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub danger: Color,
    pub success: Color,
    pub backdrop: Color,
}

impl ThemeTokens {
    pub fn from_mode(mode: UiThemeMode) -> Self {
        Self::from_appearance(
            mode,
            UiAppearance {
                font_family: koga_viewer_engine_ui::UiFontFamily::NotoSans,
                font_size: koga_viewer_engine_ui::UiFontSize::Medium,
                icon_size: koga_viewer_engine_ui::UiIconSize::Standard,
                ui_scale: koga_viewer_engine_ui::UiScalePreference::Auto,
            },
        )
    }

    pub fn from_appearance(mode: UiThemeMode, appearance: UiAppearance) -> Self {
        let resolved = mode.resolve();
        let raw = DesignTokens::from_appearance(resolved, appearance);
        Self {
            raw,
            mode,
            background: to_iced_color(raw.background),
            surface: to_iced_color(raw.surface),
            surface_alt: to_iced_color(raw.surface_alt),
            border: to_iced_color(raw.border),
            text: to_iced_color(raw.text),
            text_muted: to_iced_color(raw.text_muted),
            accent: to_iced_color(raw.accent),
            danger: to_iced_color(raw.danger),
            success: to_iced_color(raw.success),
            backdrop: to_iced_color(raw.backdrop),
        }
    }

    /// Returns the active bundled [`iced::Font`] selected in Settings → Appearance.
    pub const fn font(self) -> Font {
        Font::with_name(self.raw.font_family.family_name())
    }

    pub fn to_iced_theme(self) -> Theme {
        let name = match self.mode {
            UiThemeMode::Dark | UiThemeMode::System => "koga-viewer-dark",
            UiThemeMode::Light => "koga-viewer-light",
            UiThemeMode::HighContrast => "koga-viewer-high-contrast",
        };
        Theme::custom(
            name,
            Palette {
                background: self.background,
                text: self.text,
                primary: self.accent,
                success: self.success,
                warning: Color::from_rgb(0.95, 0.68, 0.18),
                danger: self.danger,
            },
        )
    }

    pub fn shell_style(self) -> container::Style {
        container::Style {
            background: Some(self.background.into()),
            text_color: Some(self.text),
            ..container::Style::default()
        }
    }

    pub fn toolbar_style(self) -> container::Style {
        container::Style {
            background: Some(self.surface.into()),
            text_color: Some(self.text),
            ..container::Style::default()
        }
    }

    /// Top header bar style whose upper corners match the rounded CSD window frame.
    pub fn header_bar_style(self, top_radius: f32) -> container::Style {
        container::Style {
            background: Some(self.surface.into()),
            text_color: Some(self.text),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius { top_left: top_radius, top_right: top_radius, bottom_right: 0.0, bottom_left: 0.0 },
            },
            ..container::Style::default()
        }
    }

    /// Bottom status bar style whose lower corners match the rounded CSD window frame.
    pub fn footer_bar_style(self, bottom_radius: f32) -> container::Style {
        container::Style {
            background: Some(self.surface.into()),
            text_color: Some(self.text),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius {
                    top_left: 0.0,
                    top_right: 0.0,
                    bottom_right: bottom_radius,
                    bottom_left: bottom_radius,
                },
            },
            ..container::Style::default()
        }
    }

    pub fn canvas_style(self) -> container::Style {
        container::Style {
            background: Some(self.background.into()),
            text_color: Some(self.text_muted),
            ..container::Style::default()
        }
    }

    pub fn panel_style(self) -> container::Style {
        let st = resolve_input_style(&self.raw, false);
        container::Style {
            background: Some(to_iced_color(st.background).into()),
            text_color: Some(to_iced_color(st.text_color)),
            border: Border { color: to_iced_color(st.border_color), width: st.border_width, radius: st.radius.into() },
            ..container::Style::default()
        }
    }

    /// Dedicated elevated popup surface for dropdown menus, context menus, and popovers.
    pub fn popup_style(self) -> container::Style {
        container::Style {
            background: Some(self.surface.into()),
            text_color: Some(self.text),
            border: Border { color: self.border, width: 1.0, radius: self.raw.radius_md.into() },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.28),
                offset: Vector::new(0.0, 6.0),
                blur_radius: 16.0,
            },
            ..container::Style::default()
        }
    }

    pub fn divider_style(self) -> container::Style {
        let color = if self.mode == UiThemeMode::HighContrast { self.border } else { Color { a: 0.65, ..self.border } };
        container::Style { background: Some(color.into()), ..container::Style::default() }
    }

    pub fn dialog_style(self) -> container::Style {
        let metrics = DialogMetrics::from_tokens(&self.raw);
        container::Style {
            background: Some(self.surface_alt.into()),
            text_color: Some(self.text),
            border: Border { color: self.border, width: metrics.border_width, radius: metrics.radius.into() },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.34),
                offset: Vector::new(0.0, 8.0),
                blur_radius: 22.0,
            },
            ..container::Style::default()
        }
    }

    pub fn dialog_header_style(self) -> container::Style {
        let r = DialogMetrics::from_tokens(&self.raw).radius;
        container::Style {
            background: Some(self.surface.into()),
            text_color: Some(self.text),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius { top_left: r, top_right: r, bottom_right: 0.0, bottom_left: 0.0 },
            },
            ..container::Style::default()
        }
    }

    pub fn dialog_footer_style(self) -> container::Style {
        let r = DialogMetrics::from_tokens(&self.raw).radius;
        container::Style {
            background: Some(self.surface.into()),
            text_color: Some(self.text),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius { top_left: 0.0, top_right: 0.0, bottom_right: r, bottom_left: r },
            },
            ..container::Style::default()
        }
    }

    pub fn segmented_frame_style(self) -> container::Style {
        container::Style {
            background: Some(self.surface.into()),
            text_color: Some(self.text),
            border: Border { color: self.border, width: 1.0, radius: self.raw.radius_sm.into() },
            ..container::Style::default()
        }
    }

    pub fn segment_button_style(self, status: button::Status, active: bool, edge: SegmentEdge) -> button::Style {
        let interact = match status {
            button::Status::Active => ButtonInteractState::Normal,
            button::Status::Hovered => ButtonInteractState::Hovered,
            button::Status::Pressed => ButtonInteractState::Pressed,
            button::Status::Disabled => ButtonInteractState::Disabled,
        };
        let variant = if active { ButtonVariant::Primary } else { ButtonVariant::Secondary };
        let resolved = resolve_button_style(&self.raw, variant, active, interact);
        let c = edge.corners((resolved.radius - 1.0).max(0.0));
        button::Style {
            background: (resolved.background.a > 0).then(|| to_iced_color(resolved.background).into()),
            text_color: to_iced_color(resolved.text_color),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius { top_left: c[0], top_right: c[1], bottom_right: c[2], bottom_left: c[3] },
            },
            ..button::Style::default()
        }
    }

    pub fn toggler_style(self, status: toggler::Status) -> toggler::Style {
        let (is_toggled, hovered, disabled) = match status {
            toggler::Status::Active { is_toggled } => (is_toggled, false, false),
            toggler::Status::Hovered { is_toggled } => (is_toggled, true, false),
            toggler::Status::Disabled { is_toggled } => (is_toggled, false, true),
        };
        let st = resolve_input_style(&self.raw, hovered && !disabled);
        let fg_active = if self.mode == UiThemeMode::HighContrast { Color::BLACK } else { Color::WHITE };
        toggler::Style {
            background: if is_toggled { self.accent } else { to_iced_color(st.background) }.into(),
            background_border_width: st.border_width,
            background_border_color: if is_toggled { self.accent } else { to_iced_color(st.border_color) },
            foreground: if is_toggled {
                fg_active
            } else if disabled {
                self.text_muted
            } else {
                self.text
            }
            .into(),
            foreground_border_width: 0.0,
            foreground_border_color: Color::TRANSPARENT,
            text_color: Some(if disabled {
                self.text_muted
            } else if is_toggled {
                self.text
            } else {
                self.text_muted
            }),
            border_radius: None,
            padding_ratio: 0.16,
        }
    }

    pub fn backdrop_style(self) -> container::Style {
        container::Style { background: Some(self.backdrop.into()), ..container::Style::default() }
    }

    pub fn button_style(self, status: button::Status, variant: ButtonVariant, active: bool) -> button::Style {
        let interact = match status {
            button::Status::Active => ButtonInteractState::Normal,
            button::Status::Hovered => ButtonInteractState::Hovered,
            button::Status::Pressed => ButtonInteractState::Pressed,
            button::Status::Disabled => ButtonInteractState::Disabled,
        };
        let resolved = resolve_button_style(&self.raw, variant, active, interact);
        button::Style {
            background: (resolved.background.a > 0).then(|| to_iced_color(resolved.background).into()),
            text_color: to_iced_color(resolved.text_color),
            border: Border {
                color: to_iced_color(resolved.border_color),
                width: resolved.border_width,
                radius: resolved.radius.into(),
            },
            ..button::Style::default()
        }
    }

    pub fn menu_item_style(self, status: button::Status, enabled: bool) -> button::Style {
        let hovered = enabled && matches!(status, button::Status::Hovered | button::Status::Pressed);
        let fg = if !enabled { self.text_muted } else { self.text };
        button::Style {
            background: hovered.then(|| to_iced_color(self.raw.surface_hover).into()),
            text_color: fg,
            border: Border { color: Color::TRANSPARENT, width: 0.0, radius: self.raw.radius_sm.into() },
            ..button::Style::default()
        }
    }

    pub fn thumb_button_style(self, status: button::Status, active: bool, enabled: bool) -> button::Style {
        let hovered = enabled && matches!(status, button::Status::Hovered | button::Status::Pressed);
        let border_color = if active {
            self.accent
        } else if hovered {
            self.text_muted
        } else {
            self.border
        };
        button::Style {
            background: Some(self.surface_alt.into()),
            text_color: self.text,
            border: Border {
                color: border_color,
                width: if active { 2.0 } else { 1.0 },
                radius: self.raw.radius_sm.into(),
            },
            ..button::Style::default()
        }
    }

    pub fn input_style(self, status: text_input::Status) -> text_input::Style {
        let focused = matches!(status, text_input::Status::Focused { .. });
        let resolved = resolve_input_style(&self.raw, focused);
        text_input::Style {
            background: to_iced_color(resolved.background).into(),
            border: Border {
                color: to_iced_color(resolved.border_color),
                width: resolved.border_width,
                radius: resolved.radius.into(),
            },
            icon: to_iced_color(resolved.placeholder_color),
            placeholder: to_iced_color(resolved.placeholder_color),
            value: to_iced_color(resolved.text_color),
            selection: Color { a: 0.35, ..self.accent },
        }
    }

    pub fn text_editor_style(self, status: text_editor::Status) -> text_editor::Style {
        let focused = matches!(status, text_editor::Status::Focused { .. });
        let resolved = resolve_input_style(&self.raw, focused);
        text_editor::Style {
            background: to_iced_color(resolved.background).into(),
            border: Border {
                color: to_iced_color(resolved.border_color),
                width: resolved.border_width,
                radius: resolved.radius.into(),
            },
            placeholder: to_iced_color(resolved.placeholder_color),
            value: to_iced_color(resolved.text_color),
            selection: Color { a: 0.35, ..self.accent },
        }
    }

    pub fn pick_list_style(self, status: pick_list::Status) -> pick_list::Style {
        let hovered = matches!(status, pick_list::Status::Hovered | pick_list::Status::Opened { .. });
        let resolved = resolve_input_style(&self.raw, hovered);
        pick_list::Style {
            text_color: to_iced_color(resolved.text_color),
            placeholder_color: to_iced_color(resolved.placeholder_color),
            handle_color: self.text_muted,
            background: to_iced_color(resolved.background).into(),
            border: Border {
                color: to_iced_color(resolved.border_color),
                width: resolved.border_width,
                radius: resolved.radius.into(),
            },
        }
    }

    pub fn pick_menu_style(self) -> menu::Style {
        let fg_sel = if self.mode == UiThemeMode::HighContrast { Color::BLACK } else { Color::WHITE };
        menu::Style {
            background: self.surface.into(),
            border: Border { color: self.border, width: 1.0, radius: self.raw.radius_sm.into() },
            text_color: self.text,
            selected_text_color: fg_sel,
            selected_background: self.accent.into(),
            shadow: Default::default(),
        }
    }
}
