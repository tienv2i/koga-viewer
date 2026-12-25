# `photon-image-viewer-ui-kit`

Standalone, zero-GUI (`L4`) UI-Kit crate containing shared button, switch, segmented-control, modal dialog, toolbar, floating pill-bar, vector icon, shortcut, desktop chrome, and context-menu models/metrics for **Photon Image Viewer** (`photon-image-viewer-ui-iced-kit` / `photon-image-viewer-ui-iced`).

## Modules

- `button`: `ButtonSize`, `ButtonModel`, `ButtonStyle`, `ButtonInteractState`, `SegmentEdge` (`segment_edge`), `ToggleSwitchMetrics`, `resolve_button_style`.
- `desktop`: `WindowChromeConfig`, `WindowChromeMetrics`, `WindowButtonLayout`, `TitlebarDoubleClickAction`, `WindowResizeEdge`, `detect_window_chrome_config`, `effective_ui_scale_multiplier`, `spawn_wayland_font_scale_watcher` (Wayland `text-scaling-factor` / `GDK_DPI_SCALE` + GNOME `button-layout` CSD config).
- `dialog`: `DialogMetrics` (including `clamp_size` & `clamp_offset`), `DialogViewModel`, `DialogTabModel`, `DialogFieldModel` (`is_inline_row`), `DialogButtonModel`.
- `toolbar`: `ToolbarMetrics`, `PillActionItem`, `PillBarSpec`, `PillBarMetrics`, `PillBarLayout`.
- `icons`: Normalized `[0..1]` vector geometry (`IconPrimitive`, `icon_primitives`) and 4×4 SSAA RGBA8 rasterizer (`rasterize_icon_rgba`).
- `menu` / `menu_bar`: `ContextMenuEntry`, `ContextMenuMetrics`, `build_canvas_context_menu`, `MenuBarModel`, `MenuNode`, `TopMenuSpec`.
- `shortcuts`: Viewer keyboard shortcut mapping (`ShortcutAction`, `ShortcutKey`, `ShortcutModifiers`, `resolve_viewer_shortcut`).
- Root (`lib`): `InputStyle`, `resolve_input_style`.

## Usage

1. Depend on `photon-image-viewer-ui-kit` (and `photon-image-viewer-ui-iced-kit` as the `iced` adapter).
2. Map `UiState` + `DesignTokens` from `photon-image-viewer-engine-ui` into `DialogViewModel::from_active(&ui)`, `resolve_button_style(...)`, and `ToolbarMetrics` / `PillBarSpec` + `PillBarLayout::compute(...)`.
3. Keep all component views (`components/*`) strictly routed through `kit::*` / `pill::*` adapters so themes (`Dark`, `Light`, `HighContrast`), seamless `1 px` dividers, modal locking, and pixel metrics remain consistent.
