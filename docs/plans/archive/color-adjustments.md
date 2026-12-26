# Color Adjustments Extra Tool

## Scope decisions

- Add a new `ExtraToolKind::ColorAdjustments` for whole-image editing.
- The first release includes brightness, contrast, and saturation only.
- Use integer sliders and steppers from `-100` through `100`, with `0` as the neutral value.
- Keep the original image unchanged until an explicit Save or Save Copy command commits the result.
- Add fixed in-app presets without file persistence.
- Initial presets are `Original`, `Bright`, `High Contrast`, `Muted`, and `Vivid`.
- Apply the pipeline to RGBA8 pixels while preserving every source alpha value and clamping RGB output to `0..=255`.

## Phase 1 — codec and color math

- Add `ColorAdjustParams` and `adjust_color_rgba` in `crates/codecs`.
- Implement brightness, contrast, and saturation in a documented deterministic order.
- Use integer UI values converted to normalized factors inside the codec.
- Preserve alpha and add tests for neutral identity, extremes, grayscale saturation, alpha preservation, clamp behavior, and `1x1` inputs.

## Phase 2 — engine state and commands

- Add `ColorAdjustState` with `enabled`, `saved`, `preview_baked`, and the three integer parameters.
- Add a preset enum and deterministic parameter mapping. Presets are not serialized as user files.
- Add `viewer.colorAdjust.setParams`, `applyPreset`, `reset`, `saveCopy`, and `saveOverwrite`.
- Register the undoable slot and update activation, reset, unsaved-change detection, save labels, and exhaustive matches.
- Add headless tests for defaults, commands, undo/redo, reset, presets, and save transitions.

## Phase 3 — preview controller and snapshot

- Add `color_adjust_controller.rs` in `ui-iced`.
- Keep draft values in L6 and process preview pixels outside the `Session` lock.
- Cache previews by image generation and `ColorAdjustParams`.
- Add snapshot state, draft fields, preview handle, and `UiMessage` variants.
- Route the active preview through `canvas_view` without large buffers in `UiSnapshot`.

## Phase 4 — sidebar and i18n

- Add `color_adjust_sidebar.rs` with action strip, enable row, collapsible Adjustments card, and collapsible Presets card.
- Use shared `labeled_stepper_slider_row` controls for all three values.
- Use stable card keys `color_adjust.adjustments` and `color_adjust.presets`.
- Add English and Vietnamese translations and add the tool to the picker and footer.

## Phase 5 — verification

- Verify original preservation, compare, reset, presets, Save Copy, and Save Overwrite.
- Check neutral, extreme, disabled, English/Vietnamese, Dark/Light, narrow sidebar, and `640x420`.
- Run `cargo xtask layers`, focused tests, formatting, `git diff --check`, and `cargo xtask ci`.
- Archive this plan after verification.

## Definition of done

- Brightness, contrast, and saturation work through the complete Extra Tools entry point.
- Presets work in memory and are undoable without preset files.
- Source pixels remain unchanged until save.
- English/Vietnamese parity is complete and `cargo xtask ci` passes.
