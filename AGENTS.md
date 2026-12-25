# AGENTS.md — `photon-image-viewer` AI Coder Rules

> Authoritative, high-density ruleset for AI coding agents working on **Photon Image Viewer** (`photon-image-viewer`). Follow every rule without exception.

---

## 1. App & Tech Stack

| App | Backend | Constraints |
| :--- | :--- | :--- |
| `photon-image-viewer` (`apps/photon-image-viewer`) | **`iced + wgpu`** | `0%` `egui`/`eframe`/`glow` |
| `xtask` | Headless (`0%` GUI) | `layers`, `ci`, `benchmark`, `install`, `install-dev`, `uninstall` |

- **Font**: Embed bundled UI fonts (`assets/fonts/NotoSans-Regular.ttf`, `AdwaitaSans-Regular.ttf`, `NotoSerif-Regular.ttf`) for `0 ms` OS `fontdb` scan at startup.
- **Theme**: Colors & geometry from `DesignTokens` (`L1`), ignoring OS theme widget differences (respecting `System` / `Dark` / `Light` / `HighContrast` palette modes).

---

## 2. Layer Architecture (`cargo xtask layers`)

| Layer | Crates | Scope |
| :--- | :--- | :--- |
| `L0` | `engine-core` | Domain-free kernel: `Session`, `CommandRegistry`, `Install`, `Slot`, `History`, `DebugLog`, `Journal`, `I18nCatalog`, `apischema` |
| `L1` | `engine-ui`, `codecs` | `engine-ui`: `DesignTokens`, `Locale`/i18n, `UiState`, `AppSettings`, `ControlSpec`, `ButtonVariant`, `IconId`, `DialogState`/`DialogFieldSpec`/`DialogTabSpec` (`0%` GUI). `codecs`: MIME, EXIF, decode/stream overview, mip pyramid, `ThumbnailCoordinator`, PNG/image export (`0%` GUI, `unsafe_code = "forbid"`). |
| `L2` | `engine-viewer` | Viewer domain module (`0%` GUI): playlist, zoom/pan/rotate/nav, export/print/trash handlers. Shared image logic lives in `codecs` (`L1`). |
| `L3` | `engine` | Profile assembly (`Session::viewer()`, `Session::viewer_desktop()`). |
| `L4` | `automation`, `ui-kit` | `automation`: `HeadlessRunner`, JSON-lines RPC, `LiveControlServer`, `RpcClient` (`0%` GUI). `ui-kit`: pure UI view-models/metrics/icons/desktop scale/shortcuts/menus (`0%` GUI). |
| `L5` | `ui-iced-kit`, `system-dialog` | `ui-iced-kit`: shared domain-agnostic `iced` widgets, `ThemeTokens`, `titlebar`, `ImageStage`, `pill`, `kit`, `overlay_tooltip`. `system-dialog`: `rfd` async OS/Portal dialogs + clipboard (`0%` GUI toolkit). |
| `L6` | `ui-iced` | Thin viewer UI shell (`UiSnapshot -> CommandInvocation`). |
| Exempt | `apps/photon-image-viewer`, `xtask` | `xtask`: `0%` GUI. |

**Hard rules**:
1. Strict downward deps only (`to < from`).
2. `0%` GUI crates (`iced`, `egui`, `eframe`, `winit`, `rfd`) in `L0`–`L4` and `xtask`.
3. Register every new crate in `xtask/src/layers.rs` (`TABLE`).
4. **Shared Layers First**: Build/fix reusable widgets, chrome, codecs, shortcuts, and overlays in `L1`/`L4`/`L5` with regression tests—never one-off hacks in `apps/*` or single components.

---

## 3. Engine & Module Rules (`L0`–`L3`)

1. **Registration**: `1 module = 1 register(install: &mut Install)` (slots, commands, controls, i18n). No ad-hoc wiring after `Session::from_install`.
2. **Commands**: ID format `<module>.<entity>.<action>`, valid `params_schema`, accurate `enabled` predicate, explicit `journal` & `undoable` flags.
3. **File size**: Split files > ~300 LOC into focused submodules (`state.rs`, `handlers.rs`, `controls.rs`, `i18n.rs`, `export.rs`, `trash.rs`).
4. **Headless tests**: Every `L1`–`L3` module must test 100% headlessly on `Session`.
5. **Ephemeral caches**: Thumbnail filmstrips & GPU tile textures live in `L6` (via `codecs::ThumbnailCoordinator`), never inside `Mutex<Session>` or `UiSnapshot`.

---

## 4. UI & Chrome Contract (Full spec: [docs/UI_GUIDELINES.md](docs/UI_GUIDELINES.md))

1. **Engine-First**: Business logic, validation, settings persistence, and i18n live strictly in `L0`–`L3`.
2. **100% i18n Parity (`En` + `Vi`)**:
   - Zero hardcoded UI strings in `L5`/`L6` (including dropdown options, tooltips, tab labels, zoom labels).
   - Every `tr("...")` key referenced in `L5`/`L6` MUST exist in static `i18n.rs` with non-empty `En` + `Vi` strings (never render raw `"ui.*"` / `"viewer.*"` keys); verify with unit tests.
   - All compact controls (`pick_list`, buttons, dialog labels) MUST accommodate longer `Vi` translations without clipping or overlap.
3. **Icon-First, Tooltip-Only**: Use `IconId` only (ban raw ASCII/Unicode symbols like `"X"`, `"[]"`, `"_"`). Zero prose descriptions in main UI; put explanations + shortcuts in tooltips.
4. **No Raw Widgets & Strict Button Taxonomy**: All `L6` components (`crates/ui-iced/src/components/*`) MUST build through `ui-iced-kit` (`kit`, `pill`)—enforced by `cargo xtask layers`.
   - **Dialog Action Buttons**: `ButtonSize::Standard` (`28–32 px`), bordered/filled (`Primary`/`Secondary`/`Danger`, `radius_md`).
   - **Toolbar & Chrome Buttons**: `Ghost`-first (`0` idle & `0` disabled fill/border), `24×24 px`, `radius_sm`, subtle `surface_hover`/`surface_selected` on hover/active/toggled.
   - **Segmented & Toggle Controls**: `Segmented` (`spacing = 0`, shared `1 px` border, outer `radius_sm`), `Toggle` pill (`34×18 px`).
5. **Visual System**:
   - `4 px` grid, single `1 px` hairline dividers (no double borders), soft radii from `DesignTokens`.
   - **Never Overflow & No Jumps**: `Wrapping::None` on single-line labels, disabled controls retain size/position (`text_muted`), right-click opens context menu cleanly.
6. **Dialog, Menu & Popover Contract** (Full checklist: [docs/UI_GUIDELINES.md](docs/UI_GUIDELINES.md) §2.5):
   - **Placement & Anchor**: Open slightly above geometric center (`DialogMetrics::initial_top_left`); remain **top-left anchored** on tab switches and bottom-right resize drags so Header and Tab strip never jump.
   - **Small-Window & Smart Scroll (`640×420`)**: Dialogs MUST keep Titlebar + Tab strip + Footer buttons 100% intact (including with `error` banners or dense tabs/fields), shrinking/scrolling only the Body. Dialogs, Menus, and Context Menus MUST shrink-to-fit with **zero spurious scrollbar** when space allows, and clamp + scroll cleanly when constrained.
   - **Backdrop Lock**: Modal dialogs use an `opaque` backdrop locking all background UI.
   - **Verification Gate**: Verify every new/updated dialog or menu in `En` + `Vi`, `Dark` + `Light`, normal + compact (`640×420`) window sizes, and `error`/dense states.

---

## 5. Performance & Large-Image Invariants

Design every new feature and interactive control to obey these invariants from day one:

1. **Separate Hot-Path from Full `refresh_snapshot()`**:
   - Continuous interactions (pan/zoom/rotate, pointer drag) MUST NOT call unnecessary full UI rebuilds; coalesce events and update only the changed slice.
2. **Pipelined Decode & Tiered LOD (`512×512` tiles)**:
   - Async background decode (`enable_async_decode`), `Tier 2` padded-tile mip pyramids for `> 4096 px` images, and `Tier 3` low-RAM streaming overview for ultra-large images (`> 512 MiB` raw).
   - Draw only visible tiles via `ImageStage` strictly clipped to canvas bounds (`renderer.with_layer`).
3. **No Large Buffers in `UiSnapshot` & Short `Session` Locks**:
   - Keep GPU texture handles, tile LRU caches (`MAX_ICED_CACHED_TILES`), and filmstrip thumbnails in `L6` (`ThumbnailCoordinator`); never clone large pixel buffers on snapshot sync or hold `Mutex<Session>` across heavy I/O or decode work.

---

## 6. Code Quality, Workflow & Git Discipline

- **Rust**: `edition = "2024"`, `unsafe_code = "forbid"`.
- **Clippy workspace denies**: `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, `unreachable`, `wildcard_imports`, `cognitive_complexity`, `too_many_arguments`.
- **Mandatory CI Gate**: Must pass before finishing any code change or phase:
  ```sh
  cargo xtask ci
  ```
- **Plans (`docs/plans/`)**:
  - Save active multi-step plans in `docs/plans/<slug>.md` (concise, Wave/Phase-structured with DoD).
  - **Archive on completion**: When a plan is done, move `docs/plans/<slug>.md` into `docs/plans/archive/` so `docs/plans/` only holds active work.
- **Phase Commits**:
  - After completing each phase and passing `cargo xtask ci`, commit cleanly (1 atomic commit per phase).

## 7. Release installer

- For every release, update the pinned tag in `install.sh` together with the workspace version and `Cargo.lock`. Keep the asset name, archive layout, desktop entry, checksum verification and README install instructions in sync.
- Before pushing the matching annotated tag, run `cargo xtask ci` and `bash packaging/test-install.sh vX.Y.Z dist` against the staged Linux tarball. Publish `install.sh` and its SHA-256 with every release. Verify the published installer in a temporary HOME.
