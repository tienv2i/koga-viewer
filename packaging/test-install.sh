#!/usr/bin/env bash
# Exercise the installer against the actual release archive without network access.
set -euo pipefail
tag=${1:?expected tag}
dist=${2:?release directory}
grep -Fxq "    local tag=$tag" install.sh
grep -Fxq "version = \"${tag#v}\"" Cargo.toml
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export HOME="$work/test user" XDG_DATA_HOME="$work/data"
export ASSETS="$work/assets" TAG="$tag"
mkdir -p "$ASSETS"
cp "$dist"/*.tar.gz "$ASSETS/"
(cd "$ASSETS" && sha256sum *.tar.gz > SHA256SUMS.txt)
cat > "$work/curl" <<'MOCK'
#!/usr/bin/env bash
set -eu
file="${@: -1}"
if [[ "$file" == https://github.com/tienv2i/photon-image-viewer/releases/latest ]]; then
    echo "https://github.com/tienv2i/photon-image-viewer/releases/tag/$TAG"
    exit 0
fi
[[ "$file" == "https://github.com/tienv2i/photon-image-viewer/releases/download/$TAG/"* ]]
cp "$ASSETS/${file##*/}" .
MOCK
chmod +x "$work/curl"
export PATH="$work:$PATH"
bash install.sh
bin="$HOME/.local/bin/photon-image-viewer"
revision=$(git rev-parse HEAD)
"$bin" --version | grep -Fx "photon-image-viewer ${tag#v}+${revision:0:8}"
test -s "$XDG_DATA_HOME/icons/hicolor/scalable/apps/photon-image-viewer.svg"
grep -Fxq "Exec=\"$bin\" %f" "$XDG_DATA_HOME/applications/photon-image-viewer.desktop"
echo old > "$bin"
cp "$ASSETS/SHA256SUMS.txt" "$work/good"
sed -i 's/^[a-f0-9]*/0000000000000000000000000000000000000000000000000000000000000000/' "$ASSETS/SHA256SUMS.txt"
if bash install.sh --update; then exit 1; fi
grep -Fxq old "$bin"
cp "$work/good" "$ASSETS/SHA256SUMS.txt"
# A saved installer must discover a newer release even with a stale pinned tag.
sed "s/local tag=$tag/local tag=v0.0.1/" install.sh > "$work/old.sh"
bash "$work/old.sh" --update
"$bin" --help >/dev/null
