# `photon-image-viewer` UI-Kit & Visual Design Contract

> Technical UI specification shared across `engine-ui` (`L1`), `ui-kit` (`L4`), `ui-iced-kit` (`L5`), and `ui-iced` (`L6`).

---

## 1. Single Source of Truth (`L1` `engine-ui` & `L4` `ui-kit`)

- **Tokens (`crates/engine-ui/src/tokens.rs`)**: All colors (`Dark`/`Light`/`HighContrast`) and geometry (`radius_sm`/`radius_md`, `border_width`, `button_padding`, `panel_padding`, `input_padding`, `chip_padding`, `font_size_*`) come strictly from `DesignTokens`. Keep soft `DesignTokens` radii (do not force `0 px` flat).
- **Icons (`crates/engine-ui/src/lib.rs`, `crates/ui-kit/src/icons.rs`)**: 100% vector via `IconId` + `IconPrimitive` (`4×4` SSAA raster cache in `iced`). Zero raw ASCII/Unicode symbols (`"X"`, `"[]"`, `"_"`, `"•"`, `"‹"`).
- **i18n (`crates/engine-ui/src/i18n.rs`, `crates/engine-viewer/src/i18n.rs`)**: Static embedded catalog (`En`, `Vi`), `0 ms` startup I/O. Every key must have non-empty `En` + `Vi` strings AND every `tr("...")` call in `L5`/`L6` must resolve (never leak raw key strings). Zero hardcoded English strings in dropdowns/tooltips/buttons. Controls must fit `Vi` translations without clipping.
- **Shared Chrome (`L4`/`L5`)**:
  - `Seamless IDE`: single `1 px` hairline divider between adjacent regions; never stack double borders.
  - `System Font Scale & CSD`: `ui-kit::desktop` auto-scales Wayland fonts and enables `window_titlebar` (`38 px`, 8-edge resize) on GNOME and KDE Wayland (`PHOTON_IMAGE_VIEWER_CSD`); native SSD elsewhere.
  - `SystemDialogManager` (`L5` `system-dialog`): OS/Portal `Open`/`Save`/`Folder` dialogs; close open menus before locking background.
  - `RPC Screenshot`: `ui.debug.screenshot` (`L1`) + `capture_window_screenshot_task` (`L5`).

---

## 1.5. Button & Functional Control Taxonomy (Seamless Visual Hierarchy)

Strictly separate standard action buttons from toolbar chrome and functional controls so toolbars stay clean and cohesive:

| Tier | Where Used | Visual Style & Geometry | State Behavior |
| :--- | :--- | :--- | :--- |
| **1. Standard Action Button** | Modal Dialogs (`OK`/`Cancel`/`Reset`) | `ButtonSize::Standard` (`28–32 px` h), `radius_md`, explicit `Primary` / `Secondary` / `Danger` fill + `1 px` border. Paired footer buttons equal width (`>= 84 px`). | Never place inside compact toolbars. |
| **2. Toolbar & Chrome Button** | Top Toolbar, Floating Pill Bar, Edge Nav | **Ghost-first (`0` idle & `0` disabled fill/border)** so controls sit seamlessly on `surface`. `24×24 px`, `radius_sm`. Groups separated by `1 px` hairline divider (`4 px` intra-group gap). | Hover → subtle `surface_hover` (no border pop); Active/Toggled → subtle `surface_selected`; Disabled → `0` bg/border, muted icon/text. |
| **3. Menu Items & Popups** | Context Menus | Vertically centered (`row!.height(Length::Fill)`), fixed leading `IconId::Check` gutter (ban Unicode `"●"`/`"○"`), dedicated popup surface. | Hover → subtle `surface_hover` preserving contrast; Disabled → `text_muted`. |
| **4. Segmented & Toggle Controls** | Exclusive mode switches (`<= 5` items), boolean settings | **Segmented**: `spacing = 0`, shared `1 px` border + `1 px` inner hairlines, outer corners `radius_sm`, inner `0 px`. **Toggle**: `34×18 px` pill (`ToggleSwitchMetrics`). | Active segment uses `Primary`/`bg_selected`; disabled keeps exact geometry (`text_muted`). |

---

## 2. Standard Dialog Pattern

- **Form Dialog** (Settings, Export, Print): `DialogFieldSpec` (`Text`, `Toggle` pill `34×18 px`, `Select` segmented `<=5` or `pick_list` `>5`, `Number`, `Info` hiding empty labels). Modal overlay locks background (`opaque`), draggable titlebar, bottom-right resize handle, footer `[Reset] [Live Preview] ... [OK] [Cancel]`.

## 2.5. Dialog, Menu & Popover Verification Checklist

Every new or modified modal dialog or context menu MUST pass all 7 checks before shipping:

1. **Placement & Anchor**: Opens slightly above geometric center (`DialogMetrics::initial_top_left`); switching tabs or dragging the bottom-right resize grip keeps the **top-left corner fixed** so Header and Tab strip never jump.
2. **i18n (`En` + `Vi`)**: Zero raw keys (`ui.*` / `viewer.*`), zero clipped labels, zero label/control overlap.
3. **Small-Window (`640×420`) & Smart Scroll**:
   - Inside dialogs: **Titlebar + Tab strip + Footer buttons** remain 100% intact; only the inner **Body** shrinks and activates vertical scroll.
   - Across dialogs and context menus: shrink-to-fit with **zero spurious scrollbar** when surrounding space is ample; clamp to viewport and scroll smoothly when constrained.
4. **Structure & Alignment**: Adhere to the `4 px` grid, single `1 px` hairline dividers (no double borders), and `ButtonSize::Standard` (`Primary` / `Secondary` / `Danger`) for modal footer actions.
5. **Theme & Contrast**: Verify at least `Dark` and `Light` themes — primary text, muted text, hover, active, and disabled states remain legible and distinct.
6. **Edge States (`error` & dense tabs/fields)**: Active validation `error` banners or tall multi-field tabs never overflow or clip `OK` / `Cancel` footer buttons.
7. **Backdrop Lock**: `opaque` backdrop strictly blocks all background UI.

---

## 3. Viewer Chrome (`photon-image-viewer`)

- **Top Toolbar**: `Open | Export | Print | [Film Strip] [Full Screen] ... Settings` (separate `export_image` and `print_image` dialogs; no debug/IME fields on toolbar; `auto_hide_toolbar` default `false`, `show_viewer_controls` default `true`, `show_status_bar` default `false`).
- **Floating Capsule Bottom Bar (`PillBarSpec` + `PillBarLayout`)**: `34 px` capsule (`17 px` radius) in `52 px` strip; left wing (`Zoom Out/In/Fit/100%`), center (`Prev` + `42×42 px` `Play/Pause` orb + `Next`), right wing (`Rotate L/R | Move to Trash` `Danger`). Compute layout once via `PillBarLayout::compute` with `spacing(0)` and matched `capsule_width` across `stack!` layers.
- **Trash & Context Menu**: `viewer.trash` uses Freedesktop Trash (`Del`); canvas right-click uses `ui-kit::build_canvas_context_menu`.
- **Formats & Startup**: `PNG/JPEG/WebP/GIF/BMP/TIFF/AVIF/HEIC/ICNS/ICO` synced across codecs, MIME, file dialogs, `ThumbnailCoordinator`, and `.desktop`; `StartupWindowFit::AutoFit` on file/dir launch.
