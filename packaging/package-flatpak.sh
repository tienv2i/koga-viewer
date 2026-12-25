#!/usr/bin/env bash
set -euo pipefail

TAG="${1:?usage: package-flatpak.sh <tag> <bin-dir> <out-dir>}"
BIN_DIR="$(realpath "${2:?}")"
OUT_DIR="$(realpath -m "${3:?}")"
REPO_ROOT="$(pwd)"

mkdir -p "$OUT_DIR"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

copy_dav1d() {
  local lib_dir="$1"
  mkdir -p "$lib_dir"
  for path in /usr/lib/x86_64-linux-gnu/libdav1d.so* /usr/lib64/libdav1d.so* /usr/lib/libdav1d.so*; do
    if [ -e "$path" ]; then
      cp -a "$path" "$lib_dir/"
    fi
  done
}

build_flatpak() {
  local app_id="$1"
  local app_label="$2"
  local main_bin="$3"
  local desktop_src="$4"
  local icon_png="$5"
  local icon_svg="$6"
  shift 6
  local extra_bins=("$@")

  local stage="${WORK}/${app_id}"
  local build_dir="${WORK}/build-${app_id}"
  local repo_dir="${WORK}/repo-${app_id}"
  mkdir -p "${stage}/bin" "${stage}/lib"

  cp "${BIN_DIR}/${main_bin}" "${stage}/bin/${main_bin}"
  chmod 0755 "${stage}/bin/${main_bin}"
  for b in "${extra_bins[@]}"; do
    cp "${BIN_DIR}/${b}" "${stage}/bin/${b}"
    chmod 0755 "${stage}/bin/${b}"
  done

  copy_dav1d "${stage}/lib"

  sed -E "s|^Icon=.*$|Icon=${app_id}|" "${REPO_ROOT}/${desktop_src}" > "${stage}/${app_id}.desktop"
  cp "${REPO_ROOT}/${icon_png}" "${stage}/${app_id}.png"
  cp "${REPO_ROOT}/${icon_svg}" "${stage}/${app_id}.svg"

  cat > "${WORK}/${app_id}.json" <<EOF
{
  "app-id": "${app_id}",
  "runtime": "org.freedesktop.Platform",
  "runtime-version": "24.08",
  "sdk": "org.freedesktop.Sdk",
  "command": "${main_bin}",
  "finish-args": [
    "--share=ipc",
    "--socket=fallback-x11",
    "--socket=wayland",
    "--device=dri",
    "--filesystem=home",
    "--talk-name=org.freedesktop.portal.Desktop"
  ],
  "modules": [
    {
      "name": "${app_label}",
      "buildsystem": "simple",
      "build-commands": [
        "install -Dm755 bin/* -t /app/bin/",
        "mkdir -p /app/lib && cp -a lib/* /app/lib/ || true",
        "install -Dm644 ${app_id}.desktop /app/share/applications/${app_id}.desktop",
        "install -Dm644 ${app_id}.png /app/share/icons/hicolor/128x128/apps/${app_id}.png",
        "install -Dm644 ${app_id}.svg /app/share/icons/hicolor/scalable/apps/${app_id}.svg"
      ],
      "sources": [
        {
          "type": "dir",
          "path": "${stage}"
        }
      ]
    }
  ]
}
EOF

  flatpak-builder --user --force-clean --disable-rofiles-fuse --repo="${repo_dir}" "${build_dir}" "${WORK}/${app_id}.json"
  flatpak build-bundle "${repo_dir}" "${OUT_DIR}/${app_label}-${TAG}-x86_64.flatpak" "${app_id}"
}

build_flatpak \
  "io.github.tienv2i.PhotonImageViewer" \
  "Photon-Image-Viewer" \
  "photon-image-viewer" \
  "packaging/desktop/photon-image-viewer.desktop" \
  "assets/icons/photon-image-viewer.png" \
  "assets/icons/photon-image-viewer.svg"
