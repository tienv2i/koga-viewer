# Photon Image Viewer identity and UI normalization

## Phase 1 — identity baseline — complete

- Rename the executable and application package to `photon-image-viewer`.
- Update user-facing title, CLI help, desktop entry, installer, packaging metadata, icon filenames, configuration paths, model paths, logs, and environment variables.
- Preserve supported image MIME types and verify desktop associations remain synchronized.
- Regenerate `Cargo.lock` and run `cargo xtask layers` plus focused tests.

Completed in the identity refactor. A backup branch and tag were created before
the migration, and the development build was installed with `cargo xtask install-dev
viewer --desktop`. The previous `koga-viewer` user binary, desktop entry, icon,
configuration directory, and cache directory were removed.

## Phase 2 — UI normalization — in progress

- Apply shared popup, popover, WidgetCard, titlebar, typography, and token rules through `ui-iced-kit`.
- Remove remaining hardcoded identity strings and audit i18n, toolbar controls, menus, dialogs, and compact layouts.
- Verify Dark/Light, En/Vi, and 640x420 dialog states.

Completed so far:

- Added shared `themed_pick_list` and `widget_card` primitives to
  `crates/ui-iced-kit`.
- Reorganized Extra Tools into WidgetCards with a title, single divider, and
  padded body.
- Removed the unsaved-changes warning. Switching or closing a tool discards its
  draft and restores the last committed image state.
- Expanded color adjustment controls with swatch, hexadecimal input, RGB sliders,
  and shared numeric stepper controls.
- Added stepper controls to Denoise luma, chroma, detail, and strength values.

Remaining work:

- Apply the shared stepper control to the remaining Background Remover,
  Watermark Remover, and Gemini numeric fields where it improves editing.
- Check narrow sidebar layout and Vietnamese label widths.
- Verify the updated dialogs, popovers, and cards in both color modes, both
  locales, and the compact `640x420` window state.

## Definition of done

- No stale `photon-image-viewer` identity remains in runtime or packaging paths except the backup branch/tag and historical archive documents.
- `cargo xtask ci` passes.
- Installer and desktop entry reference only `photon-image-viewer`.

## Verification record

The following checks have passed during the completed phases:

- `cargo check --workspace`
- `cargo xtask layers`
- `cargo check -p photon-image-viewer-ui-iced`
- `cargo test -p photon-image-viewer-engine-viewer extra_tools --lib`
- `cargo fmt --all`
- `git diff --check`

The full `cargo xtask ci` gate passes on the current tree. Remaining visual
verification is manual and covers narrow sidebar widths plus Dark/Light and
En/Vi compact states.
