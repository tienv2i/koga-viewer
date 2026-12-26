#!/usr/bin/env bash
# Install this release for the current Linux user.
set -euo pipefail

main() {
    local tag=v1.2.0
    local releases=https://github.com/tienv2i/photon-image-viewer/releases
    local latest
    if (( $# > 1 )) || [[ $# == 1 && $1 != --update ]]; then
        echo "Usage: bash install.sh [--update]" >&2
        return 2
    fi
    if [[ ${1:-} == --update ]]; then
        latest=$(curl --proto '=https' -fsSIL --retry 3 -o /dev/null -w '%{url_effective}' "$releases/latest")
        tag=${latest#"$releases/tag/"}
        if [[ ! $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
            echo "Unable to resolve the latest stable GitHub release." >&2
            return 1
        fi
    fi
    local base="$releases/download/$tag"
    local bundle="photon-image-viewer-$tag-x86_64-unknown-linux-gnu"
    local archive="$bundle.tar.gz"
    local bin="${HOME:?}/.local/bin"
    local data="${XDG_DATA_HOME:-$HOME/.local/share}"
    local command_name

    if [[ $(uname -s) != Linux || $(uname -m) != x86_64 ]]; then
        echo "Photon Image Viewer requires Linux x86_64." >&2
        return 1
    fi
    for command_name in curl tar sha256sum awk install mktemp; do
        command -v "$command_name" >/dev/null || { echo "Missing $command_name" >&2; return 1; }
    done

    if [[ "$bin" != /* || "$data" != /* || "$bin" =~ [[:cntrl:]] || "$bin" == *['"`$\']* ]]; then
        echo "Unsupported HOME or XDG_DATA_HOME for desktop installation." >&2
        return 1
    fi
    work=$(mktemp -d)
    trap 'rm -rf -- "$work"' EXIT
    cd "$work"
    echo "Downloading Photon Image Viewer $tag..."
    for file in SHA256SUMS.txt "$archive"; do
        curl --proto '=https' -fsSL --retry 3 -o "$file" "$base/$file"
    done
    awk -v name="$archive" '$2 == name {print $1 "  " name}' SHA256SUMS.txt | sha256sum --check --strict -
    tar -xzf "$archive" --no-same-owner -- "$bundle/photon-image-viewer" "$bundle/icons/photon-image-viewer.svg" "$bundle/photon-image-viewer.desktop"
    # Check runtime dependencies before replacing an existing installation.
    "$bundle/photon-image-viewer" --help >/dev/null

    # Quote the absolute executable path even when the desktop session lacks ~/.local/bin.
    export PHOTON_IMAGE_VIEWER_EXEC="$bin/photon-image-viewer"
    awk '/^Exec=/ {
        path=ENVIRON["PHOTON_IMAGE_VIEWER_EXEC"]
        gsub(/%/, "%%", path)
        print "Exec=\"" path "\" %f"
        next
    } {print}' "$bundle/photon-image-viewer.desktop" > photon-image-viewer.desktop
    install -Dm644 "$bundle/icons/photon-image-viewer.svg" "$data/icons/hicolor/scalable/apps/photon-image-viewer.svg"
    install -Dm644 photon-image-viewer.desktop "$data/applications/photon-image-viewer.desktop"
    mkdir -p "$bin"
    staged=$(mktemp "$bin/.photon-image-viewer.XXXXXXXX")
    trap 'rm -rf -- "$work"; rm -f -- "$staged"' EXIT
    install -m755 "$bundle/photon-image-viewer" "$staged"
    mv -fT "$staged" "$bin/photon-image-viewer"
    if command -v update-desktop-database >/dev/null; then
        update-desktop-database "$data/applications" || echo "Could not refresh desktop cache." >&2
    fi
    echo "Installed Photon Image Viewer $tag at $bin/photon-image-viewer"
}

main "$@"
