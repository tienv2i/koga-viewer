---
name: photon-dialog-verify
description: >-
  Visual and ergonomic verification runbook for photon-painter modal dialogs,
  menus, context menus, popovers, and i18n layouts. Activate after editing UI
  layout, dialog tabs, themes, or En/Vi translations to run the 7-point check
  across normal and compact (640x420) windows.
---

# Photon Painter Dialog & Menu Verification

Reference checklist: [docs/UI_GUIDELINES.md](../../../docs/UI_GUIDELINES.md) §2.5.

## 7-Point Verification Gate

1. **Placement & Anchor**: Opens at optical center (`DialogMetrics::initial_top_left`). Switching tabs or dragging the bottom-right resize handle keeps the **top-left corner fixed** (header and tab strip never jump).
2. **i18n (`En` + `Vi`)**: Zero raw keys (`painter.*` / `ui.*`), zero clipped labels, zero label/control overlap (especially long Vietnamese labels in vertical-tab Settings and Options bars).
3. **Small Window (`640×420`) & Smart Scroll**:
   - Titlebar + Tab strip + Footer buttons stay 100% visible; only the Body shrinks/scrolls.
   - Zero spurious scrollbar when space is ample; smooth clamped scrolling when constrained.
4. **Structure & Alignment**: `4 px` grid, single `1 px` hairline dividers (no double borders), `ButtonSize::Standard` (`Primary`/`Secondary`/`Danger`) in modal footers only.
5. **Theme & Contrast**: Check `Dark` and `Light` (and `HighContrast` when modifying tokens). Text, muted text, hover, active, and disabled states remain distinct and legible.
6. **Edge States**: Active `error` banners and dense multi-field tabs never push `OK` / `Cancel` off-screen.
7. **Backdrop Lock**: `opaque` backdrop blocks background clicks/scrolls (except canvas-interactive floating panels such as `Refine Edge` / `Color Range`).

## Live Capture Runbook

Use `photon-painter-cli --attach <addr>` (and `cua-driver` when interactive clicks, tab switches, or window resizes are needed):

1. Toggle locale/theme via engine commands:
   - `ui.locale.set` (`{"locale":"en"}` / `{"locale":"vi"}`)
   - `ui.theme.set` (`{"theme":"dark"}` / `{"theme":"light"}`)
2. Open the target surface (`settings.open`, `painter.layer.openStyle`, `painter.filter.geminiDewatermark.open`, etc.).
3. Capture screenshots:
   ```sh
   photon-painter-cli --attach <addr> screenshot /tmp/verify-en-dark.png
   ```
   Repeat for `en-light`, `vi-dark`, `vi-light`, compact `640×420`, and an `error`/dense-tab state.
4. Inspect every captured image with `read_file` and report any clipping, overlap, wrong button tier, raw key, or double border.
5. If a live desktop instance is unavailable, explicitly report that visual verification was skipped and still ensure headless layout/i18n unit tests pass.
