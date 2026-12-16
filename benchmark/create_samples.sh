#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${1:-$ROOT_DIR/benchmark/samples}"

cd "$ROOT_DIR"

echo "== Generating 512..4K multi-format samples (PNG, JPG, WebP, TIFF, BMP, AVIF, HEIC, ICNS, ICO) =="
cargo xtask benchmark create-sample-image \
  --out-dir "$OUT_DIR" \
  --presets 512,1k,2k,4k \
  --orientations both \
  --formats png,jpg,webp,avif,heic \
  --pattern grid

echo "== Generating icon samples (ICNS, ICO) =="
cargo xtask benchmark create-sample-image \
  --out-dir "$OUT_DIR" \
  --presets 512 \
  --orientations landscape \
  --formats icns,ico \
  --pattern gradient

echo "== Generating 8K..16K ultra-large samples (landscape & portrait) =="
cargo xtask benchmark create-sample-image \
  --out-dir "$OUT_DIR" \
  --presets 8k,16k \
  --orientations both \
  --formats png,jpg,webp,tiff \
  --pattern grid
