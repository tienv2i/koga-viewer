# Photon Image Viewer identity and UI normalization

## Phase 1 — identity baseline

- Rename the executable and application package to `photon-image-viewer`.
- Update user-facing title, CLI help, desktop entry, installer, packaging metadata, icon filenames, configuration paths, model paths, logs, and environment variables.
- Preserve supported image MIME types and verify desktop associations remain synchronized.
- Regenerate `Cargo.lock` and run `cargo xtask layers` plus focused tests.

## Phase 2 — UI normalization

- Apply shared popup, popover, WidgetCard, titlebar, typography, and token rules through `ui-iced-kit`.
- Remove remaining hardcoded identity strings and audit i18n, toolbar controls, menus, dialogs, and compact layouts.
- Verify Dark/Light, En/Vi, and 640x420 dialog states.

## Definition of done

- No stale `photon-image-viewer` identity remains in runtime or packaging paths except the backup branch/tag and historical archive documents.
- `cargo xtask ci` passes.
- Installer and desktop entry reference only `photon-image-viewer`.
