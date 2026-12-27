# Photon Image Viewer Architecture

**Engine-first & command-driven** Rust image viewer workspace powered by `iced + wgpu`, cleanly separated into a headless Engine Core (`L0`–`L3`), Shared Media Codecs (`L1`), Automation/RPC & Pure UI-Kit (`L4`), Shared `iced` UI-Kit (`L5`), and a thin `iced + wgpu` Viewer shell (`L6`).

All UI styling derives from `DesignTokens` in `engine-ui` and bundles UI fonts (`assets/fonts/NotoSans-Regular.ttf`, `AdwaitaSans-Regular.ttf`, `NotoSerif-Regular.ttf`) for `0 ms` OS `fontdb` startup. Ephemeral visual caches (filmstrip thumbnails, GPU tile texture LRU pools) coordinate directly in `L6` using `photon-image-viewer-codecs::ThumbnailCoordinator` (`L1`) without locking `Session`, while primary application state (`LoadedImage`, commands, validation, journal, settings) stays strictly inside `Engine`. Debugging captures flow via `ui.debug.screenshot` (`L1`) -> `ui-iced-kit::capture_window_screenshot_task` (`L5`) -> `codecs::save_rgba8_png` (`L1`) -> `ui.debug.completeScreenshot`.

## Layering (`cargo xtask layers`)

```text
Exempt        apps/photon-image-viewer        iced + wgpu viewer entry point (`Photon Image Viewer`)
L6            crates/ui-iced          Viewer iced+wgpu shell & components built on `ui-iced-kit`
L5            crates/system-dialog    Shared OS/Portal async Open/Save/Folder file dialog manager & clipboard (`rfd`, `arboard`, 0% GUI toolkit)
L5            crates/ui-iced-kit      Shared domain-agnostic iced UI-Kit, ThemeTokens, window_titlebar (GNOME and KDE Wayland CSD), app_window_icon, pill bar, modal overlay, debug screenshot capture & ImageStage
L4            crates/ui-kit           Shared pure button, desktop (Wayland font scale & GNOME chrome), dialog tabs, input, pill bar, shortcut & context menu models/metrics (0% GUI)
L4            crates/automation       HeadlessRunner, JSON-lines RPC, LiveControlServer, RpcClient (0% GUI)
L3            crates/engine           App profile assembly (`Session::viewer()`, `Session::viewer_desktop()` with `~/.config/photon-image-viewer/settings.json`)
L2            crates/engine-viewer    Viewer state, playlist, zoom/pan/rotate/nav, export/print/trash handlers (0% GUI)
L1            crates/codecs           Shared media codecs (`0%` GUI, `unsafe_code = "forbid"`): MIME, EXIF, streaming overview, mip pyramid, thumbnail coordinator, export & PNG load/save (`decode_png_rgba8`, `save_rgba8_png`)
L1            crates/engine-ui        Shared UI Contract: DesignTokens, i18n, ControlSpec, DialogFieldSpec, DialogTabSpec, AppSettings, StartupWindowFit, `ui.debug.screenshot` (0% GUI)
L0            crates/engine-core      Session, CommandRegistry, Install, Slot, History, DebugLog, Journal, I18nCatalog, apischema
Exempt        xtask                   `layers`, `ci`, `benchmark`, `install`, `install-dev`, `uninstall`
```

## Key Guidelines

- AI coding rules & workflow: [AGENTS.md](../AGENTS.md)
- UI-Kit & visual design contract: [docs/UI_GUIDELINES.md](UI_GUIDELINES.md)
- Sample benchmark assets generator: [benchmark/README.md](../benchmark/README.md)
