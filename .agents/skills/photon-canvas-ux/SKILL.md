---
name: photon-canvas-ux
description: >-
  Canvas interaction, 3-mode control scheme (Photoshop, Krita, Hybrid), touch
  parity, and GPU hot-path performance invariants for photon-painter. Activate
  when adding or editing canvas tools, gestures, scroll-wheel actions, modifier
  drags, shortcuts, cursors, or interactive previews.
---

# Photon Painter Canvas UX & Performance

## 1. 3-Mode `CanvasControlScheme` Contract (`L1` `engine-ui`)
Route every gesture, wheel action, modifier drag, and single-key shortcut through pure predicates on `CanvasControlScheme` — **never** write ad-hoc `if krita` / `krita_canvas_mode` booleans:

- **`Photoshop`**: plain scroll pans (`Alt+Scroll` zooms), `Alt+Right-Drag` resizes brush, `Shift+Click` connects straight stroke, `Ctrl+Drag` temp-moves, `1..0` = Opacity, `M` = Marquee.
- **`Krita` (default)**: plain scroll zooms, `Shift+Left-Drag` resizes brush, `Ctrl+Click` samples color on Brush/Eraser, `Shift+Space/Middle` rotates, `1/2/4/5/6` = Zoom/Rotate, `M` = Mirror.
- **`Hybrid`**: Krita navigation/scroll/resize (`Shift+Drag` resizes, `Shift+Click` connects straight stroke) + Photoshop shortcuts (`1..0` = Opacity, `M` = Marquee, `Shift+M` = Mirror, `Ctrl+Drag` temp-moves, `Alt+Click` samples color).

Add unit tests exercising **all 3 schemes** for every new canvas input or shortcut.

## 2. Five Performance Invariants
1. **Separate hot-path from `refresh_snapshot()`**: never rebuild menus, sidebar, thumbnails, or histogram during continuous pointer drag, scrubber drag, pan/zoom/rotate, or transform.
2. **GPU-first interactive preview**: render drag previews via GPU quads/UV/overlays; commit CPU raster/resample on release or `Commit`.
3. **Dirty-rect / `256×256` tile bounds**: never scan, clone, or re-upload the full canvas for local edits.
4. **Viewport / proxy LOD**: run live slider previews for full-image `O(W×H)` effects on visible viewport or downscaled proxy/mip; run full-res only on `OK` / `Commit`.
5. **Thin `UiSnapshot` & short `Session` locks**: keep GPU textures, mip caches, and thumbnails in `L6` LRU/revision-keyed caches.

## 3. Interaction Parity Checklist
- Handle `iced::Event::Touch` directly before mouse guards on interactive stages, scrubbers, and color pickers.
- Isolate right-click (context menu/picker only — never paints/selects/commits).
- Respect `rotation + mirror_h` in `draw_brush_cursor` and transform/crop cursor overrides.
- Route Quick Mask & Layer Mask painting through `ActiveStrokeSession` with tile-safe snapshot compositing.
- Hoist `CoverageBuffer` tile lookup outside inner pixel loops.
