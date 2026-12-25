#!/usr/bin/env bash
set -euo pipefail

TAG="${1:?usage: package-appimage.sh <tag> <bin-dir> <out-dir> <appimagetool>}"
BIN_DIR="${2:?}"
OUT_DIR="${3:?}"
APPIMAGETOOL="${4:?}"

mkdir -p "$OUT_DIR"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

copy_dav1d() {
  local lib_dir="$1"
  mkdir -p "$lib_dir"
  local found=0
  for path in /usr/lib/x86_64-linux-gnu/libdav1d.so* /usr/lib64/libdav1d.so* /usr/lib/libdav1d.so*; do
    if [ -e "$path" ]; then
      cp -a "$path" "$lib_dir/"
      found=1
    fi
  done
  if [ "$found" -eq 0 ]; then
    echo "warning: libdav1d.so not found on host" >&2
  fi
}

build_appimage() {
  local app_label="$1"
  local main_bin="$2"
  local desktop_src="$3"
  local icon_name="$4"
  local icon_png="$5"
  local icon_svg="$6"
  shift 6
  local extra_bins=("$@")

  local appdir="${WORK}/${app_label}.AppDir"
  mkdir -p \
    "${appdir}/usr/bin" \
    "${appdir}/usr/lib" \
    "${appdir}/usr/share/applications" \
    "${appdir}/usr/share/icons/hicolor/128x128/apps" \
    "${appdir}/usr/share/icons/hicolor/scalable/apps"

  cp "${BIN_DIR}/${main_bin}" "${appdir}/usr/bin/${main_bin}"
  chmod 0755 "${appdir}/usr/bin/${main_bin}"
  for b in "${extra_bins[@]}"; do
    cp "${BIN_DIR}/${b}" "${appdir}/usr/bin/${b}"
    chmod 0755 "${appdir}/usr/bin/${b}"
  done

  copy_dav1d "${appdir}/usr/lib"

  cp "$desktop_src" "${appdir}/${icon_name}.desktop"
  cp "$desktop_src" "${appdir}/usr/share/applications/${icon_name}.desktop"
  cp "$icon_png" "${appdir}/${icon_name}.png"
  cp "$icon_png" "${appdir}/usr/share/icons/hicolor/128x128/apps/${icon_name}.png"
  cp "$icon_svg" "${appdir}/usr/share/icons/hicolor/scalable/apps/${icon_name}.svg"
  ln -sf "${icon_name}.png" "${appdir}/.DirIcon"

  cat > "${appdir}/AppRun" <<EOF
#!/usr/bin/env bash
set -euo pipefail
HERE="\$(dirname "\$(readlink -f "\$0")")"
export PATH="\$HERE/usr/bin:\$PATH"
export LD_LIBRARY_PATH="\$HERE/usr/lib:\${LD_LIBRARY_PATH:-}"
exec "\$HERE/usr/bin/${main_bin}" "\$@"
EOF
  chmod 0755 "${appdir}/AppRun"

  local out_file="${OUT_DIR}/${app_label}-${TAG}-x86_64.AppImage"
  APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 "$APPIMAGETOOL" --no-appstream "$appdir" "$out_file"
  chmod 0755 "$out_file"
}

build_appimage \
  "Photon-Image-Viewer" \
  "photon-image-viewer" \
  "packaging/desktop/photon-image-viewer.desktop" \
  "photon-image-viewer" \
  "assets/icons/photon-image-viewer.png" \
  "assets/icons/photon-image-viewer.svg"
