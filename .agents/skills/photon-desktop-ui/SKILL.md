---
name: photon-desktop-ui
description: >-
  Standardized desktop UI architecture and component rules for photon-painter
  (iced + wgpu). Activate when designing, implementing, refactoring, or auditing
  dialogs, toolbars, sidebars, menus, popovers, panels, WidgetCard forms, icons, theme tokens, or
  i18n strings across L1 (engine-ui), L4 (ui-kit), L5 (ui-iced-kit), and L6
  (ui-iced-painter).
---

# Photon Painter Desktop UI

Authoritative contract: [docs/UI_GUIDELINES.md](../../../docs/UI_GUIDELINES.md)
and [references/widget-map.md](./references/widget-map.md).

## Workflow

1. **Place logic in the lowest shared layer (`to < from`)**:
   - `L1` (`engine-ui`): `DesignTokens`, `IconId`, `Locale`/i18n, `DialogState`, `StudioDialogState`, `AppSettings`, pure preferences.
   - `L4` (`ui-kit`): layout metrics, view-models (`DialogViewModel`, `StudioDialogViewModel`), `icon_primitives`, `MenuBarModel`, `desktop` scaling.
   - `L5` (`ui-iced-kit`): reusable `iced` widgets, `ThemeTokens`, `kit`, `studio`, `layers_panel`, `scrubber`, `canvas_studio_dialog`, `titlebar`.
   - `L6` (`ui-iced-painter`): thin shell mapping `UiSnapshot -> CommandInvocation`. Never duplicate shared widgets or chrome in `L6`.

2. **Match 1 of 5 standard layout patterns**:
   - **A — Options Toolbar**: `32 px` strip, `24 px` controls (`CompactScrubber` `82–96 px`, `pick_list`, `24×24` Ghost icons), horizontal `scrollable`. Never pin Zoom/Export on non-Zoom tools.
   - **B — Form / Vertical-Tab Dialog**: `DialogFieldSpec` driven via `dialog_model_overlay`. Use `"tab_placement": "left"` + `"preferred_width": 680.0` for multi-section dialogs (like Settings) with automatic compact dropdown fallback under `516 px`.
   - **C — 2-Col Editor Dialog**: live preview strip on top, fixed `210–230 px` visual picker left, parameter rows right.
   - **D — Master–Detail Manager**: left searchable list (`Built-in` with `IconId::Lock` / `Custom`), right fixed `190–220 px` preview + full-width vertical actions.
   - **E — 5-Region Canvas Studio Dialog**: `canvas_studio_dialog_overlay` (Titlebar, optional top toolbar, Left ToolRail/Panel, Center GPU Stage, Right Accordion Sidebar, Footer).

   - **[WidgetCard](../../../docs/UI_GUIDELINES.md#24-widgetcard)** for grouped settings within these layouts. Use one continuous outline, a dedicated inset title row with optional badge/actions, a full-width 1 px divider and a padded body. Avoid fieldset legends and duplicate frames. Right-align labels beside inputs. Reflow peer cards by available width (3 → 2 → 1) and check aligned dividers in both locales and all themes.

3. **Enforce the 6-tier Button & Control Taxonomy**:
   - **Standard (`28–32 px`, `radius_md`)**: modal footers (`OK`/`Cancel`/`Reset`), Home cards, Manager detail actions only.
   - **Toolbar / Chrome (`Ghost`-first, `0` idle & `0` disabled fill/border)**: `24×24` (Options/Panels) or `28×28` (ToolRail), `radius_sm`. Never pop blue borders or grey boxes on disabled Ghost buttons.
   - **Menu Items**: vertically centered (`height: Fill`), fixed `IconId::Check` gutter (no `"●"`/`"○"`).
   - **Value / Picker Triggers (`24 px`, `surface_alt` + `1 px` border)**: `pick_list`, `BrushPresetTrigger`, `CompactScrubber`, `ColorSwatch`.
   - **Segmented & Toggle**: `spacing = 0` shared border (`<= 5` items); `34×18 px` pill toggle (`toggle_control`).
   - **Session Commit / Cancel (`24 px` `Primary`/`Danger`)**: far right of Options Toolbar only during active interactive sessions.

4. **Non-negotiable visual & i18n rules**:
   - **Zero raw widgets in `L6`**: always check `references/widget-map.md` first.
   - **Zero hardcoded UI strings**: every label, tooltip, tab, dropdown option, and zoom text goes through `tr("...")` with non-empty `En` + `Vi` entries.
   - **Zero hardcoded colors**: derive colors from `ThemeTokens` / `DesignTokens` (only translucent backdrop/shadow alphas or semantic overlay constants belong outside tokens).
   - **Zero ASCII/Unicode icons**: use `IconId` + `vector_icon_widget` only (ban `"X"`, `"×"`, `"✕"`, `"●"`, `"○"`, `"▾"`, `"▸"`, `"[]"`, `"_"`).
   - **Icon-first, zero prose**: explanations and shortcuts live in tooltips via `overlay_safe_tooltip`.
   - **Never overflow / no layout jumps**: `Wrapping::None` on single-line labels, `truncate_filename_preserving_ext` / `truncate_path_middle`, disabled controls keep size and position.

5. **Close the loop**:
   - Run `photon-dialog-verify` after any dialog/menu/popover/i18n edit.
   - Run `cargo xtask ci` before committing.

## Collapsible WidgetCard headers

- WidgetCards that support collapse MUST place the toggle button at the trailing edge of the header.
- Use an upward chevron (`ChevronUp`) while the card body is collapsed.
- Use a right-facing chevron (`ChevronRight`) while the card body is expanded.
- Keep the title and toggle aligned in the same header row, preserve the card divider, and hide only the body when collapsed.
- Reuse the shared `widget_card_collapsible` primitive and a stable state key for every equivalent sidebar card.
