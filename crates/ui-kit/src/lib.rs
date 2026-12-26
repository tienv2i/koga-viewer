//! Shared pure UI-Kit models, tokens, button styles, and modal dialog specs (`L4`, zero GUI).
//!
//! Consumed by `photon-image-viewer-ui-iced-kit` and `photon-image-viewer-ui-iced` so buttons, inputs, toolbars,
//! menus, shortcuts, and modal dialogs share unified visuals and layout rules.

pub mod button;
pub mod desktop;
pub mod dialog;
pub mod icons;
pub mod menu;
pub mod menu_bar;
pub mod shortcuts;
pub mod size_form;
pub mod toolbar;

use photon_image_viewer_engine_ui::{DesignTokens, Rgba8};

pub use button::{
    ButtonInteractState, ButtonModel, ButtonSize, ButtonStyle, SegmentEdge, ToggleSwitchMetrics, resolve_button_style,
    segment_edge,
};
pub use desktop::{
    DesktopEnv, DesktopSessionEnv, FontScaleWatcher, MAX_FONT_SCALE, MIN_FONT_SCALE, TitlebarDoubleClickAction,
    WindowButtonLayout, WindowChromeConfig, WindowChromeMetrics, WindowControlButton, WindowResizeEdge,
    classify_desktop_env, detect_desktop_env, detect_system_font_scale, detect_window_chrome_config,
    effective_ui_scale_multiplier, is_wayland_session, parse_kcmfonts_dpi_scale, resolve_ui_scale,
    spawn_wayland_font_scale_watcher,
};
pub use dialog::{
    DialogButtonModel, DialogFieldModel, DialogMetrics, DialogTabModel, DialogViewModel,
    VERTICAL_TAB_COMPACT_BREAKPOINT, VERTICAL_TAB_RAIL_WIDTH,
};
pub use icons::{ALL_ICONS, IconPrimitive, icon_primitives, rasterize_icon_rgba};
pub use menu::{
    ContextMenuEntry, ContextMenuMetrics, build_app_menu, build_canvas_context_menu, compute_context_entries_width,
};
pub use menu_bar::{
    MENU_VIEWPORT_MARGIN_PX, MENU_WIDTH_MAX_PX, MENU_WIDTH_MIN_PX, MenuBarMetrics, MenuBarModel, MenuNode, TopMenuSpec,
    compute_menu_nodes_width, compute_menu_rows_width, estimate_menu_text_width,
};
pub use shortcuts::{NavKeyAction, ShortcutAction, ShortcutKey, ShortcutModifiers, resolve_viewer_shortcut};
pub use size_form::{
    CROP_PRESETS, CropDragHandle, RESIZE_PRESETS, SizeFormState, SizeLockField, SizeLocks, SizePresetSpec, SizeUnit,
    apply_crop_drag, format_hex_rgb, format_ratio, hit_test_crop_handle, parse_hex_rgba, parse_ratio, reduce_ratio,
};
pub use toolbar::{PillActionItem, PillBarLayout, PillBarMetrics, PillBarSpec, ToolbarMetrics, ViewerPillMetrics};

/// Resolved text input colors shared across UI kits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputStyle {
    pub background: Rgba8,
    pub text_color: Rgba8,
    pub placeholder_color: Rgba8,
    pub border_color: Rgba8,
    pub border_width: f32,
    pub radius: f32,
}

pub const fn resolve_input_style(tokens: &DesignTokens, focused: bool) -> InputStyle {
    InputStyle {
        background: tokens.background,
        text_color: tokens.text,
        placeholder_color: tokens.text_muted,
        border_color: if focused { tokens.accent } else { tokens.border },
        border_width: tokens.border_width,
        radius: tokens.radius_sm,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use photon_image_viewer_engine_ui::{ButtonVariant, UiThemeMode};

    #[test]
    fn primary_button_uses_accessible_contrast_on_all_themes() {
        for mode in [UiThemeMode::Dark, UiThemeMode::Light, UiThemeMode::HighContrast] {
            let tokens = DesignTokens::from_mode(mode);
            let style = resolve_button_style(&tokens, ButtonVariant::Primary, false, ButtonInteractState::Normal);
            assert_ne!(style.background, style.text_color);
            assert_eq!(style.border_color, tokens.accent);
        }
    }

    #[test]
    fn all_icons_rasterize_non_empty_coverage() {
        for &icon in ALL_ICONS {
            let rgba = rasterize_icon_rgba(icon, 24, Rgba8::rgb(240, 244, 248));
            assert_eq!(rgba.len(), 24 * 24 * 4);
            assert!(rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0), "icon {icon:?} produced blank bitmap");
        }
    }
}
