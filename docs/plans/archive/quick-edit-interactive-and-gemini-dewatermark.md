# Quick Edit Enhancements + Gemini Dewatermark Plan

## Scope
1. **Color Picker (Padding Fill)**: Interactive color picker in `L5` (`quick_edit_kit.rs`) with live swatch, `#RRGGBB` Hex input, RGB sliders, and quick swatches.
2. **Interactive Resizable Crop Box**: Hit-test & drag solver in `L4` (`ui-kit::size_form`) for all 8 handles + move, respecting `SizeLocks` (Width/Height/Ratio), dynamic resize cursors in `L6`, live draft preview during drag, and 1 coalesced undoable `viewer.edit.setCrop` on release.
3. **Gemini Logo / Watermark Remover (`ExtraToolKind::GeminiLogoRemover`)**: Pure-Rust reverse-alpha + harmonic inpainting in `L1` (`codecs::gemini_dewatermark`), undoable `GeminiWatermarkState` & commands in `L2`, full `En` + `Vi` i18n, live non-destructive preview + Compare Original + Save Copy / Save in `L6`.

## DoD
- All 3 features work non-destructively with Undo/Redo and Compare Original.
- `cargo xtask ci` passes with 0 warnings and all tests green.
