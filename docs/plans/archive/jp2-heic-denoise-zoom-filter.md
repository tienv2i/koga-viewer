# JP2 / HEIC, Denoise & Preview/Zoom Filter Plan

> Active multi-step roadmap consolidating the analysis of three enhancements for `photon-image-viewer`. Each phase should pass `cargo xtask ci` and land as one atomic commit. Archive to `docs/plans/archive/` once complete.

## Hard Constraints
- Strict layer deps (`L0`–`L6`, `cargo xtask layers`), `unsafe_code = "forbid"`, `MIT OR Apache-2.0` compatible dependencies.
- 100% `En` + `Vi` i18n parity; zero hardcoded UI strings in `L5`/`L6`; compact-window (`640×420`) safe.
- No large pixel buffers inside `UiSnapshot` or `Mutex<Session>`; keep hot-path pan/zoom free of full `refresh_snapshot()`.
- Keep `settings.json` backward-compatible (e.g., existing `anti_aliasing: bool`).

---

## Wave 1 — Preview / Zoom Filter (`L1` + `L5` + `L6`)
*Fastest standalone win; also improves visual inspection when testing Denoise & JP2/HEIC.*

- **Phase 1.1 — `PreviewFilter` setting & `ImageStage` modes**
  - `L1` (`crates/engine-ui/src/settings.rs`, `lib.rs`, `i18n.rs`): add `PreviewFilter` enum (`auto`, `bilinear`, `nearest` initially; extensible for shader modes), migrate/sync with existing `anti_aliasing: bool` and `settings.antiAliasing.toggle`, add `En` + `Vi` labels, live preview in Settings.
  - `L5` (`crates/ui-iced-kit/src/image_stage.rs`): accept `PreviewFilter` (in `Auto`, use `Linear` when zooming out and optional `Nearest` at high zoom or `Linear` otherwise; snap carefully at `1:1` unrotated).
  - `L6` (`crates/ui-iced/src/components/canvas_view.rs`): wire `PreviewFilter` across normal/tiled, AI preview, and `QuickEdit` preview branches.
  - **DoD**: Settings dropdown + live preview + backward-compatible `settings.json` + unit/IT tests + `cargo xtask ci`.

- **Phase 1.2 — Custom WGSL GPU resampling shader** *(optional follow-up)*
  - `L5` (`crates/ui-iced-kit`): add `iced_wgpu::primitive::Primitive` WGSL renderer supporting `Sharp Bilinear`, `Bicubic` (`Catmull-Rom` / `Mitchell-Netravali`), `Lanczos2`/`Lanczos3`, and separate downscale/upscale options.
  - `L1` (`crates/codecs/src/decode.rs`): account for wider filter taps when drawing tiled LODs (currently `TILE_GUARD_PX = 1` — raise to `2` for Bicubic / `3` for Lanczos3, or clamp in shader to avoid tile seams).
  - **DoD**: No visible seams on tiled `> 4096 px` images, smooth pan/zoom/rotate, `cargo xtask ci` green.

---

## Wave 2 — JP2 Support & HEIC/HEIF Hardening (`L1` + `L4` + `L5` + `Packaging`)

- **Phase 2.1 — JP2 / J2K viewing (pure-Rust)**
  - Choose & benchmark pure-Rust crate (`j2k`/`pure_jpeg2k` vs `jpeg2k` ≥ 0.11 / `openjp2` vs `hayro-jpeg2000`) for `unsafe_code = "forbid"`, license, 8/16-bit, alpha (`cdef`), and reduced-resolution decode.
  - `L1` (`crates/codecs/src/mime.rs`, `decode.rs`, `stream.rs`, `thumbnail.rs`, `icns.rs`):
    - Add `image/jp2`, `image/jpx`, `image/x-jp2-codestream`, magic bytes (`jP  \r\n\x87\n`, `FF 4F FF 51`), extensions (`.jp2`, `.j2k`, `.j2c`, `.jpc`, `.jpx`), keeping `detect_isobmff_mime` accurate.
    - Wire decoder, dimension probe, reduced-res overview/thumbnail fast-path when supported by chosen crate, and optional JP2 chunk decoding in `.icns`.
    - Optional CLI fallback (`opj_decompress`, `magick`).
  - `L5` (`crates/system-dialog/src/lib.rs`): add JP2 extensions to `VIEWER_IMAGE_EXTS` (+ test).
  - Sync desktop MIME list in `packaging/desktop/photon-image-viewer.desktop` and `xtask/src/main.rs` (ideally verify parity with `SUPPORTED_IMAGE_MIME_TYPES` in tests).
  - Add real pixel-decode IT tests in `crates/engine/tests/it/main.rs` and `jp2` support in `xtask/src/benchmark.rs`.
  - **DoD**: Opens `.jp2`/`.j2k` headlessly and in GUI, large image respects `DecodeBudget`, `cargo xtask ci` green.

- **Phase 2.2 — HEIC / HEIF hardening**
  - *Open decision*: choose decoder strategy — (a) system `libheif` + CLI fallback, (b) CLI fallback improvements only (avoids bundling HEVC decoder patents in public releases), or (c) pure-Rust `heic`/`heic-rs` with CLI fallback.
  - `L1` (`crates/codecs/src/exif.rs`, `decode.rs`, `thumbnail.rs`):
    - Handle ISOBMFF `irot`/`imir` & `Exif` item orientation without double-rotating when CLI/libheif already applies orientation.
    - Ensure `ffmpeg` fallback selects the primary image stream (not alpha/thumbnail/aux).
    - Add embedded thumbnail item fast-path (or reduced-res decode) for filmstrip performance.
  - `L5` (`crates/system-dialog/src/lib.rs`): add `heif`, `hif` to `PAINTER_OPEN_EXTS` if needed.
  - Packaging & tests: update `packaging/nfpm.yaml`, `package-appimage.sh`, `package-flatpak.sh`, and `README.md` if adding runtime deps; add real decode IT test in `crates/engine/tests/it/main.rs`.
  - **DoD**: Real HEIC photo (including rotated/grid/alpha) decodes cleanly without double-rotation, `cargo xtask ci` green.

*(Exporting to JP2/HEIC stays out of scope for now; `EXPORT_FORMATS` remains unchanged.)*

---

## Wave 3 — Denoise Tool (`L1` + `L2` + `L6`)

- **Phase 3.1 — Pure-Rust denoise core (`L1`)**
  - `crates/codecs/src/denoise.rs`:
    - YCbCr (or OkLab) luma/chroma split, alpha-safe filtering (no color bleeding from `alpha == 0`), `lerp(orig, denoised, strength)` mix, optional subtle detail recovery.
    - MAD Laplacian/high-pass auto noise estimator (`sigma`).
    - Algorithms:
      - `Fast`: **Guided Filter** (`O(W·H)` via box filter) + strong **Chroma Denoise**.
      - `Despeckle`: **Adaptive Median** (`|p - median| > T`) for salt-and-pepper, scans, medical/radar JP2.
    - Guard-bordered tiled runner (`512×512` + halo) for seam-free full-res processing.
  - Unit tests using synthetic noisy images asserting PSNR improvement and alpha preservation.
  - **DoD**: Pure-Rust `denoise.rs` with headless tests, `cargo xtask ci` green.

- **Phase 3.2 — Engine state & UI shell (`L2` + `L6`)**
  - `L2` (`crates/engine-viewer/src/denoise.rs`, `state.rs`, `lib.rs`, `extra_tools.rs`, `i18n.rs`): add `ExtraToolKind::Denoise` (or integrate into `QuickEdit` — confirm before coding), undoable `DenoiseState`, commands `viewer.denoise.*`, auto-activation & unsaved-changes prompt, `En` + `Vi` i18n keys.
  - `L6`: async debounced preview controller (runs on `overview` or active ROI, never blocks UI thread) + sidebar UI via `ui-iced-kit` (method picker, Auto Estimate, Luma/Chroma/Detail/Strength sliders, Compare Original, Undo/Redo, Save / Save Copy).
  - **DoD**: Interactive preview, Undo/Redo, Compare Original, Save/Save Copy, verified in `En` + `Vi`, `Dark` + `Light`, `640×420`, `cargo xtask ci` green.

- **Phase 3.3 — Advanced pure-Rust mode (`Balanced`)**
  - Add **Fast NLM (integral image)** or **Wavelet Thresholding (Haar/db2, BayesShrink)** to `denoise.rs`, benchmarked at 4K.
  - **DoD**: Measurable texture-retention improvement over `Fast`, acceptable background latency, `cargo xtask ci` green.

- **Phase 3.4 — Neural AI Denoise (`ONNX` via `ort`)**
  - Extract shared atomic `.part` download helper from `bg_onnx.rs` and `watermark_onnx.rs` (e.g., `crates/codecs/src/onnx_download.rs`).
  - Add `crates/codecs/src/denoise_onnx.rs` supporting **FFDNet** (~2–5 MB, accepts noise-level map `sigma`, practical on CPU) and optionally **SCUNet** (~35–70 MB, handles mixed ISO + JPEG/HEIC compression artifacts).
  - Run tiled inference with overlap + feather blend (matching `watermark_onnx.rs` context-crop pattern).
  - **DoD**: Model download/delete/cache works cleanly, tiled output has no seams, `cargo xtask ci` green.

---

## Open Decisions Before Coding
1. **Order of execution**: Start with **Wave 1** (Preview/Zoom Filter), **Wave 2** (JP2/HEIC), or **Wave 3** (Denoise)?
2. **HEIC strategy**: System `libheif`, CLI-only hardening (no bundled HEVC patent exposure), or pure-Rust `heic` + CLI fallback?
3. **Denoise placement & scope**: Standalone `ExtraToolKind::Denoise` vs inside `QuickEdit`; pure-Rust only first vs include `ONNX` (`FFDNet`/`SCUNet`)?
4. **Zoom Filter depth**: `Auto / Bilinear / Nearest` only (`Phase 1.1`) or include custom `wgpu` WGSL shader (`Phase 1.2`) right away?
