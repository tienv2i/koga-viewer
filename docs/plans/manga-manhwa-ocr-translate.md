# Plan: Dual View (Manga), Infinite Scroll (Manhwa), Vertical-Tab Settings & Lazy OCR/Translate

> Reference design: `kogaview` (`ViewerDualSpread.qml`, `ViewerWebtoonView.qml`, `ViewerTranslateOverlay.qml`, `kogaview-plugin-translate`, `kogaview-plugin-ai-ocr`), adapted cleanly to `photon-image-viewer`'s `L0`–`L6` (`iced + wgpu`, `unsafe_code = "forbid"`).

---

## Wave 1 — Vertical-Tab Settings Dialog & OCR/Translate Settings Tab (`L1` / `L4` / `L5`)

**Goal**: Upgrade `DialogState` / `dialog_model_overlay` to support vertical left-rail tabs (with automatic compact dropdown fallback under `516 px` width for `640×420` windows) and add a dedicated `OCR & Translate` tab in Settings.

1. **`L1` (`engine-ui`)**:
   - Add `DialogTabPlacement` (`Top`, `Left`) and optional `preferred_width: Option<f32>` to `DialogState` (default `Top` for existing dialogs; `Left` + `680.0` for Settings).
   - Add persisted `AppSettings` fields:
     - `ocr_translate_enabled: bool` (default `false` — feature toggle in Settings → `OCR & Translate`)
     - `ocr_default_engine: OcrEngineKind` (`Tesseract` | `MangaOcr` | `RapidOcr`)
     - `ocr_source_lang: String` (`"eng"` / `"jpn"` / `"jpn_vert"` / `"vie"` / `"chi_sim"` / `"kor"`)
     - `ocr_target_lang: String` (`"vi"` / `"en"` / `"ja"` / `"zh-CN"` / `"ko"`)
     - `ai_auto_unload_secs: u32` (default `120`, `0` = keep loaded)
   - Add the `OCR & Translate` `DialogTabSpec` to `settings.open` with full `En` + `Vi` i18n keys.
2. **`L4` (`ui-kit`) & `L5` (`ui-iced-kit`)**:
   - Update `DialogViewModel` and `kit::dialog_model_overlay` to render a left vertical tab rail (`164 px` wide, `1 px` hairline divider, top-left anchored, no jumps on tab switch) when `tab_placement == Left && dialog_width >= 516.0`, and automatically collapse to a compact `themed_pick_list` selector on narrow/compact (`640×420`) viewports.
3. **DoD**:
   - Headless tests for vertical-tab layout, compact `640×420` fallback, `AppSettings` round-trip, and `En`/`Vi` i18n audit pass (`cargo xtask ci`).

---

## Wave 2 — Fast Header Probing (`ispe`/JP2), Dual View (Manga) & Infinite Scroll (Manhwa) (`L1` / `L2` / `L5` / `L6`)

**Goal**: Add `Single`, `DualSpread` (Manga), and `ManhwaScroll` (Infinite Scroll) reading modes with zero layout shift, bounded VRAM, and **Edit strictly disabled in Dual/Manhwa**.

1. **`L1` (`codecs`)**:
   - Add `probe_image_dimensions(path, mime) -> Result<(u32, u32)>`:
     - Pure-Rust ISOBMFF `ispe` + `irot` box parser (reads first few KB for **AVIF/HEIC** — never spawns `ffmpeg` or `dav1d` just to probe dimensions).
     - Uses `probe_jp2_dimensions` for **JP2/J2K/JPX**.
     - Uses `image::image_dimensions` + EXIF orientation swap for PNG/JPEG/WebP/TIFF/BMP/GIF.
   - Add `PageDecodeCoordinator` (mirroring `ThumbnailCoordinator`):
     - Bounded async decode pool (concurrency capped at 2 for heavy AVIF/HEIC), latest-wins priority for visible pages + `±2` prefetch, cancellation when scrolled out of viewport.
     - Target-edge scaled decode: `decode_jp2_overview_from_path(path, target_edge)` for **JP2**, `decode_via_ffmpeg_pam(path, Some(target_edge))` for **HEIC**, and bounded `target_edge` downscale for **AVIF**/others.
2. **`L2` (`engine-viewer`)**:
   - Add `ViewMode` (`Single`, `DualSpread`, `ManhwaScroll`) + `manga_rtl: bool`, `manga_cover_separate: bool`, `manga_page_gap: u16` (`0..=64`), `manhwa_fit_mode` (`Auto`/`Width`/`Height`/`Original`) to `ViewerState` & commands (`viewer.viewMode.set`, `viewer.viewMode.options`).
   - Implement pure `compute_spreads(dimensions, separate_cover)` (page 0 standalone cover; any landscape `w > h` standalone solo spread; prevents off-by-one pairing shifts) and spread-aware `viewer.next`/`viewer.prev`.
   - **Hard Edit Disable in Dual/Manhwa**:
     - `enabled` predicates on `viewer.extraTools.*`, `viewer.edit.*`, `viewer.denoise.*`, `viewer.colorAdjust.*`, `viewer.bg.*`, `viewer.watermark.*`, `viewer.gemini.*` return `Err` whenever `view_mode != ViewMode::Single`.
     - Switching from `Single` → `DualSpread` / `ManhwaScroll` immediately closes Extra Tools (`extra_tools_open = false`) and calls `reset_extra_tool_states(s)`.
3. **`L5` (`ui-iced-kit`) & `L6` (`ui-iced`)**:
   - **Dual View**: render 2 height-normalized quads (`target_h = max(left_h, right_h)`) inside shared `ImageStage` with `page_gap`, supporting pan/zoom/rotate at 60 fps.
   - **Manhwa Scroll**: virtualized vertical strip widget (`L5`) using pre-probed aspect ratios + `medianNaturalWidth` (sampled from first 20 pages), `0.4×–3.0×` column zoom preserving viewport center + 150 ms debounced `decodeTargetWidth`, `panX`, LRU eviction (`MAX_CACHED_PAGES = 12`), and debounced `current_index` sync.
   - **Coordinate-mapping API (fixes historical Dual/Manhwa scan bug)**:
     - Expose unified `map_canvas_rect_to_page(rect) -> Option<(PathBuf, [u32; 4])>` and `map_page_rect_to_canvas(path, [u32; 4]) -> Option<Rectangle>` across **Single**, **Dual** (hit-tests `left_rect` vs `right_rect` independently!), and **Manhwa** (hit-tests scrolled `content_y` page slot!).
   - Toolbar mode selector (`Single` | `Dual` | `Manhwa`) + options popover (`RTL`, `Cover`, `Gap`, `Fit`); Extra Tools button automatically disabled when `view_mode != Single`.
4. **DoD**:
   - Unit tests for ISOBMFF `ispe` probe, `compute_spreads`, edit-gating in Dual/Manhwa, coordinate mapping in Dual/Manhwa, and `cargo xtask ci` pass.

---

## Wave 3 — Lazy-Loaded AI OCR & Translate (`Tesseract` + `Manga-OCR` + `RapidOCR`) (`L1` / `L2` / `L6`)

**Goal**: Port 3-engine OCR + Google Translate + interactive bubble overlay, gated by Settings → `OCR & Translate`, with lazy ONNX loading, warm-up, auto-unload, and **100% JP2/HEIC/AVIF compatibility**.

1. **`L1` (`codecs`)**:
   - `ocr_onnx.rs`:
     - **Lazy-loaded + Warm-Up + Idle Auto-Unload `AiOcrRuntime`**: zero startup cost; `ort::Session` instances for `manga_ocr` (`l0wgear/manga-ocr-2025-onnx`) and `rapidocr` (`SWHL/RapidOCR` PP-OCRv4) are loaded on first use or explicit `warm_up(engine)`, cached in a background worker, and dropped automatically after `ai_auto_unload_secs` of inactivity.
     - On-demand model download/delete into shared `models_dir` (same pattern as `bg_onnx` / `watermark_onnx`).
   - `translate.rs`:
     - **Unified decoder path (fixes historical JP2 scan bug)**: ALWAYS decode the source image via `codecs::decode::decode_dynamic_image_from_path(path)` (supporting **JP2/J2K/JPX**, **AVIF**, **HEIC**, EXIF orientation, and all standard formats) before cropping `[x, y, w, h]`. Never call raw `image::open(path)`!
     - `tesseract` backend with Tier-1 manga preprocessing (2× Lanczos3 upscale for small crops `< 420×140`, 2%–98% contrast stretch, automatic normal + inverted polarity retry, `--psm 5` for `jpn_vert` / `--psm 6` for horizontal, plus TSV full-page grouping).
     - Google Translate client via workspace `ureq` (no `curl` subprocess) when `target_lang` is non-empty; 100% offline when `OCR only`.
2. **`L2` (`engine-viewer`)**:
   - `translate.rs`: per-path `BTreeMap<PathBuf, Vec<TranslationBlock>>`, sidecar JSON save/load/delete, commands (`viewer.translate.toggle`, `viewer.translate.run`, `viewer.translate.warmUp`, `viewer.translate.save`, `viewer.translate.clear`).
   - All commands gated by `AppSettings.ocr_translate_enabled == true` (allowed in `Single`, `DualSpread`, and `ManhwaScroll`!).
3. **`L6` (`ui-iced`)**:
   - Interactive Translate/OCR overlay (works identically across `Single`, `Dual`, and `Manhwa` via Wave 2's coordinate mapper):
     - Floating top bar: Engine (`Tesseract` / `Manga-OCR` / `RapidOCR`), Source ↔ Target language + swap `⇄`, Mode (`Translate` / `OCR`), Full-page scan, Review mode, Translucent bubbles, Font scale, Save/Clear.
     - Automatically triggers background `warm_up(selected_engine)` when the overlay opens (if ONNX model is downloaded).
     - Renders per-page bubbles on both pages in Dual mode and all visible pages in Manhwa mode.
4. **DoD**:
   - Unit tests verifying JP2/PNG crop decoding + coordinate mapping on Dual & Manhwa + Settings toggle gating + lazy/warm-up/unload lifecycle, and full `cargo xtask ci` pass.
