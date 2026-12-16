# Background Remover (rembg) & Watermark Remover Plan

## Scope
1. **Background Remover (`ExtraToolKind::AiBackgroundRemover`)**:
   - Built-in pure-Rust Smart Auto (border-seeded flood-fill + color matting), Color Key (with Color Picker), and optional local `rembg` CLI integration (`u2net`, `isnet-general-use`, `birefnet-general`, `u2net_human_seg`, `silueta`).
   - Refinement: Tolerance, Edge Feather, Edge Shrink/Expand, Contiguous Only, Invert Mask.
   - Output Background: Transparent, Solid Color (Color Picker), Blur Background (bokeh).
   - Preview Mode: Composite Result vs Alpha Mask.
   - Non-destructive, Undo/Redo, Compare Original, Save Copy / Save.

2. **Watermark Remover (`ExtraToolKind::AiWatermarkRemover`)**:
   - Multi-region support (`Add Region`, `Remove`, `Clear All`, `Rectangle` / `Ellipse`) with interactive draggable/resizable active region on Canvas.
   - Methods: `Smart Inpaint` (harmonic diffusion), `Auto Detect` (bright/dark stroke mask + inpaint), `Clone Patch` (feathered adjacent texture copy).
   - Controls: Strength, Feather, Sensitivity, Show Region Boxes.
   - Non-destructive, Undo/Redo, Compare Original, Save Copy / Save.

## DoD
- All 4 Extra Tools (`QuickEdit`, `AiBackgroundRemover`, `AiWatermarkRemover`, `GeminiLogoRemover`) fully implemented.
- `cargo xtask ci` passes with 0 warnings and all tests green.
