# Quick Edit Tool Implementation Plan

> Non-destructive Quick Edit tool (Rotate, Flip, Crop, Resize + Padding) with shared `SizeForm` (3-lock constraint solver), `engine-core` Undo/Redo history, live preview, and safe Save/Export.

---

## Architecture & Scope

| Phase | Layer | Crates | Deliverable |
| :--- | :--- | :--- | :--- |
| **Phase 1** | `L1` | `codecs`, `engine-ui` | Pure RGBA8 edit pipeline (`rotate_90`, `flip`, `crop`, `resize_with_padding` with `FitMode`, `Anchor9`, `PadFill`, `ResampleFilter`) + new `IconId` variants (`FlipHorizontal`, `FlipVertical`, `Rotate180`, `Lock`, `Unlock`, `Eye`) |
| **Phase 2** | `L2` | `engine-viewer`, `engine` | Undoable `QuickEditState` slot (`add_undoable_slot`), `QuickEditTab`, `viewer.edit.*` commands, `En` + `Vi` i18n, integration with `viewer.exportFile`, headless tests including `engine.history.undo`/`redo` |
| **Phase 3** | `L4` | `ui-kit` | Pure `SizeFormState` / `SizeLocks` / `RatioSpec` (`a.b` & `a/b` parser, GCD display, `px`/`%`, max-2-locks constraint solver, Crop & Resize presets) + vector icon paths + `Ctrl+Z` / `Ctrl+Shift+Z` / `Ctrl+Y` shortcuts |
| **Phase 4** | `L5` | `ui-iced-kit` | `right_tool_sidebar` sticky footer slot, `size_dimensions_form`, `anchor_grid_3x3`, `color_swatch_row`, `ImageStage` flip/crop/padding live preview support |
| **Phase 5** | `L6` | `ui-iced` | Quick Edit UI inside `extra_tools_sidebar.rs` (Action strip Undo/Redo/Compare/Reset, 3 tabs Transform/Crop/Resize+Padding, sticky footer Output Summary + Save Copy/Save), interactive Crop overlay & live preview in `canvas_view.rs`, full `snapshot.rs` & `lib.rs` wiring |
| **Phase 6** | Verification | All | `cargo xtask ci` (layers, clippy, tests, fmt), archive plan to `docs/plans/archive/` |

---

## Definition of Done (DoD)

1. **Non-destructive**: Source `LoadedImage` is never mutated by interactive edits; Reset / Undo / Redo always recomputes from source.
2. **Undo / Redo**: `QuickEditState` is an undoable `engine-core` slot (`O(1)` snapshot); `Ctrl+Z` / `Ctrl+Shift+Z` / `Ctrl+Y` and sidebar buttons work seamlessly without affecting zoom/pan.
3. **Shared `SizeForm`**: Used by both Crop (`X/Y` + `W/H [px/%][lock]` + `Ratio [a.b|a/b][swap][lock]` + `Presets`) and Resize (`W/H [px/%][lock]` + `Ratio [a.b|a/b][swap][lock]` + `Presets`).
4. **Resize + Padding**: Supports `Scale`, `Fit + Pad` (Contain with `Anchor9` + `Transparent`/`SolidColor`), and `Add Pad` (Uniform or `T/R/B/L` margin with `Transparent`/`SolidColor`).
5. **100% i18n (`En` + `Vi`) & UI-Kit compliance**: Zero hardcoded strings, zero raw widgets in `L6`, `cargo xtask ci` passes cleanly.
