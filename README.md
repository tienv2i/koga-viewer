# Photon Image Viewer (`photon-image-viewer`)

Fast, GPU-accelerated, engine-first image viewer built with Rust, `iced`, and `wgpu`.

Uses a layered headless Engine Core (`L0`–`L3`), Shared Media Codecs (`L1`), Pure UI-Kit (`L4`), Shared `iced` UI-Kit (`L5`), thin `iced + wgpu` Viewer shell (`L6`), and bundled fonts (`assets/fonts/NotoSans-Regular.ttf`, `AdwaitaSans-Regular.ttf`, `NotoSerif-Regular.ttf` — zero system `fontdb` scan at startup).

## Highlights

- **Supported Image Formats**: `PNG`, `JPEG`, `WebP`, `GIF`, `BMP`, `TIFF`, `AVIF` (in-process `avif-native`/`dav1d`), `JP2`/`J2K`/`JPX` (pure-Rust `hayro-jpeg2000`), `HEIC`/`HEIF` (via optional `ffmpeg`/`libheif`/`imagemagick`), `ICNS`, `ICO` with EXIF auto-orientation and IFD1 embedded thumbnail extraction.
- **High-Speed Pipelined Decoding**: `BufReader` streaming, `Tier 2` `512×512` padded-tile mip pyramids for `> 4096 px` images, `Tier 3` low-RAM streaming overview (`> 512 MiB` raw PNG/TIFF/JPEG), async background sibling scan, and local GUI GPU thumbnail LRU cache (`ThumbnailCoordinator`).
- **Desktop Polish & Automation**: Native Wayland `text-scaling-factor` scaling + GNOME-aware `window_titlebar` (`PHOTON_IMAGE_VIEWER_CSD`), custom SVG/PNG app icon (`assets/icons/photon-image-viewer.*`), persistent settings (`~/.config/photon-image-viewer/settings.json`), tabbed Settings (`General`, `Appearance`, `Debug` IME test), floating capsule bottom bar, EN/VI i18n, keyboard shortcuts, locked modal dialogs with Live Preview, Freedesktop Trash (`Del`), and loopback TCP JSON-lines RPC (`LiveControlServer`).

## Install or update from GitHub

On Linux x86_64 with glibc, Bash, curl, GNU tar, coreutils, awk and the dav1d runtime, run the following as your normal user.

```sh
curl -fsSL https://github.com/tienv2i/photon-image-viewer/releases/latest/download/install.sh | bash
```

To upgrade with a saved script (v1.0.3 or newer), run `bash install.sh --update`. It resolves the latest stable GitHub release and reinstalls it without changing your settings. Running the script without arguments installs its pinned release.

Open **Menu → About Photon Image Viewer** or run `photon-image-viewer --version` to see the release version and the eight-character Git revision. Builds without Git metadata show the release version alone.

Each release's script downloads its matching archive, checks SHA-256 and tests the binary before replacing `~/.local/bin/photon-image-viewer`. Launch Photon Image Viewer from the applications menu or run `~/.local/bin/photon-image-viewer`. The desktop entry and icon use `$XDG_DATA_HOME`, defaulting to `~/.local/share`.

## Build, Test, Benchmark & Install

```sh
# Full verification (fmt, architecture layers + ui-kit rules, clippy -D warnings, all workspace tests)
cargo xtask ci

# Generate sample images for decode benchmarking (512px..16k landscape/portrait)
cargo xtask benchmark create-sample-image --sizes 512,4k,16k --formats png,jpg,webp,avif,heic

# Install release binary, icon & desktop entry
cargo xtask install viewer --desktop

# Install debug/dev binary
cargo xtask install-dev viewer --desktop

# Uninstall
cargo xtask uninstall viewer
```

## Run

```sh
cargo run --release -p photon-image-viewer -- path/to/image.png
```

## Documentation

- Architecture & layered crates: [docs/architecture.md](docs/architecture.md)
- AI coding rules & workflow: [AGENTS.md](AGENTS.md)
- UI-Kit & visual design contract: [docs/UI_GUIDELINES.md](docs/UI_GUIDELINES.md)
- Benchmark suite: [benchmark/README.md](benchmark/README.md)
