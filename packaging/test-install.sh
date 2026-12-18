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
[[ "$file" == "https://github.com/tienv2i/koga-viewer/releases/download/$TAG/"* ]]
cp "$ASSETS/${file##*/}" .
MOCK
chmod +x "$work/curl"
export PATH="$work:$PATH"
bash install.sh
bin="$HOME/.local/bin/koga-viewer"
"$bin" --help >/dev/null
test -s "$XDG_DATA_HOME/icons/hicolor/scalable/apps/koga-viewer.svg"
grep -Fxq "Exec=\"$bin\" %f" "$XDG_DATA_HOME/applications/koga-viewer.desktop"
echo old > "$bin"
cp "$ASSETS/SHA256SUMS.txt" "$work/good"
sed -i 's/^[a-f0-9]*/0000000000000000000000000000000000000000000000000000000000000000/' "$ASSETS/SHA256SUMS.txt"
if bash install.sh; then exit 1; fi
grep -Fxq old "$bin"
cp "$work/good" "$ASSETS/SHA256SUMS.txt"
bash install.sh
"$bin" --help >/dev/null
