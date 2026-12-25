---
name: photon-feature-parity
description: >-
  End-to-end feature delivery workflow for photon-painter across layers L0–L6,
  i18n (En/Vi), CLI parity, MCP Code Mode schema discovery, and CI discipline.
  Activate when adding a new engine command, tool, filter, setting, or dialog
  feature.
---

# Photon Painter Feature Parity Workflow

## Checklist

1. **Plan concisely** in `docs/plans/<slug>.md` (Wave/Phase structure + DoD) for multi-step work; archive into `docs/plans/archive/` immediately when done.
2. **Layer order (`cargo xtask layers`)**:
   - `L0` (`engine-core`) → `L1` (`engine-ui`, `codecs`, `ai-runtime`) → `L2` (`engine-painter`) → `L3` (`engine`) → `L4` (`automation`, `ui-kit`, `mcp`) → `L5` (`ui-iced-kit`, `system-dialog`) → `L6` (`ui-iced-painter`).
   - Strict downward deps only (`to < from`). Zero GUI crates in `L0`–`L4`, `cli`, `xtask`.
3. **Engine registration & strict schema (`L0`–`L3`)**:
   - `1 module = 1 register(install: &mut Install)`.
   - Command ID `<module>.<entity>.<action>`, explicit `journal` & `undoable`, non-empty `label` + `summary`.
   - Every parameterized command MUST declare explicit `properties` (`type`, `enum`, bounds, `required`) in `params_schema` and return `EngineError::InvalidParams` on unknown/invalid values. Never leave `{"type": "object"}` on a command that reads `args`.
   - No GUI-only `*.placeholder` / `*Stub` commands in `CommandRegistry`.
4. **i18n parity (`En` + `Vi`)**:
   - Add every new key with non-empty `En` + `Vi` strings in static `i18n.rs`.
   - Ensure zero raw keys leak in `L5`/`L6`.
5. **CLI & MCP parity**:
   - Verify the feature works deterministically headlessly via `photon-painter-cli` (`run` / `batch`) and is discoverable via MCP `search` + `execute` (accurate `params_schema` + keywords in `summary`).
6. **File hygiene & testing**:
   - Split files growing past `~300 LOC` into focused submodules.
   - Add headless `Session` unit tests for every `L1`–`L3` change.
7. **Gate & atomic commit**:
   - Pass `cargo xtask ci` (`fmt`, `layers`, `clippy -D warnings`, `cargo test --workspace`).
   - Commit 1 clean atomic commit per phase/wave. Include `Based-on: photocraft v<ver> (<sha>)` when porting from `photocraft`.
