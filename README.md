# SFM

SFM is a native desktop file manager built with Tauri 2 and Rust. It provides a
familiar tabbed, multi-view interface for browsing local and network files,
managing filesystem operations, and organizing frequently used folders.

![SFM file manager showing the Home directory](screenshots/main.png)

## Features

- Tabbed directory browsing with Back, Forward, and location history
- Grid, list, grouped-list, and virtualized large-directory views
- Sorting, filtering, hidden files, custom themes, and resizable list columns
- Inline rename, folder creation, permanent delete, copy, cut, and paste
- Copy/conflict choices, progress reporting, cancellation, and transfer safety
- Local and provider-aware search
- Workspace shortcuts, Recent, Dashboard, Devices, and network locations
- ZIP, tar, 7z, gzip, xz, and bzip2 archive support where available
- Properties, permissions, open-with handling, and folder size calculation
- PNG, JPEG, GIF, BMP, WebP, ICO, SVG, and supported video thumbnails
- Internal drag-and-drop plus native file drag-and-drop
- Persistent tabs, view preferences, workspace order, and window layout

SFM is a work in progress. Linux and Windows have the broadest implementation;
some workflows still have platform or provider-specific acceptance gaps. See
[CONVERSION_PLAN.md](docs/CONVERSION_PLAN.md) for the detailed implementation and
verification matrix.

## Development

### Prerequisites

- Rust and Cargo
- Node.js 24 and npm
- Tauri v2 platform dependencies
- Linux build dependencies for WebKitGTK and libarchive

On Debian/Ubuntu, the Linux CI setup is a useful dependency reference:

```bash
sudo apt-get install -y \
  libwebkit2gtk-4.1-dev \
  libxdo-dev \
  libssl-dev \
  libayatana-appindicator3-dev \
  librsvg2-dev \
  libarchive13t64 \
  patchelf
```

Install JavaScript dependencies and start the desktop app:

```bash
npm ci
npm run dev
```

The development command can also be invoked directly:

```bash
npm run tauri -- dev
```

If the Tauri file watcher fails, start without it:

```bash
npm run dev -- --no-watch
```

The bridge bundle is generated before development and builds:

```bash
npm run build:bridge
```

For a standalone debug binary that uses bundled frontend assets:

```bash
cargo build --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol
```

## Platform behavior

### Linux

- Requires X11 or XWayland
- GVFS/GIO network locations and devices are supported where the desktop
  environment exposes them
- Archive operations use native libarchive
- Video thumbnails require FFmpeg 6.1 or later
- Permanent Delete, copy, move, previews, mounts, search, and drag-and-drop
  have varying levels of native acceptance coverage

SFM forces the GTK X11 backend on every Linux launch because native Wayland
has rendering bugs. Wayland desktops need XWayland enabled.

### Windows

- Local filesystem operations, multiple views, archive workflows, shell
  thumbnails, network locations, and external app launching are implemented
- Folder and file operations continue to mature; live SMB and packaged
  acceptance remain areas of verification

Install dependencies and build Windows installers with:

```powershell
npm ci
npm run build:windows
```

This writes MSI and NSIS installers under
`src-tauri/target/release/bundle/msi/` and
`src-tauri/target/release/bundle/nsis/`.

## Tests

Build the JavaScript bridge and run the Playwright renderer suite:

```bash
npm run build:bridge
npx playwright install chromium
npm run test:renderer
```

The renderer tests use mocked Tauri commands and do not test the native
filesystem integration.

Run Rust tests:

```bash
cargo test --manifest-path src-tauri/Cargo.toml
```

The repository also contains platform smoke-test scripts and native X11
acceptance runs. Details and known limits are recorded in
[CONVERSION_PLAN.md](docs/CONVERSION_PLAN.md).

## Linux benchmark

On December 14, 2026, the SFM development build at `9f12ace` used **67.5% less
CPU and 28.5% less memory while scrolling** than Nautilus 50.2.2 in a folder
of 1,000 text files. These are medians from three trials per app on a private
1100 × 750 headless desktop. CPU is relative to one logical core. Memory is
proportional set size (PSS) across each app's process group.

| Metric | SFM (XWayland) | Nautilus (Wayland) |
| --- | ---: | ---: |
| Idle CPU | 0.17% | 4.16% |
| Scrolling CPU | 37.07% | 113.91% |
| Idle memory | 229.5 MiB | 300.2 MiB |
| Scrolling memory | 247.4 MiB | 346.0 MiB |

The comparison uses Python 3, XWayland, labwc, wlr-randr, xdotool,
dbus-run-session and `/usr/bin/nautilus`. Run from the repository root
with an existing SFM development executable and permission to read the
benchmark processes' `/proc/<pid>/smaps_rollup` files.

```bash
dbus-run-session -- python3 benchmark/sfm-nautilus-wayland-bench.py --sfm src-tauri/target/debug/sfm
```

Omit `--sfm src-tauri/target/debug/sfm` to measure `/usr/bin/sfm`. The runner
prints each trial and saves a timestamped file in `benchmark/results/`.
See the [benchmark methodology and historical results](benchmark/readme.md)
for sampling details and variation between runs.

## Releases

The GitHub Actions draft-release workflow builds:

- DEB, RPM, and AppImage packages on Ubuntu
- MSI and NSIS installers on Windows

The workflow validates that the package, Cargo, npm, lockfile, and release-tag
versions match before building. Trigger it manually with an existing tag such
as `sfm-0.1.4` or `v0.1.4`. Use a tag containing the workflow and its
[Windows validation scripts](docs/windows-release.md). Set `create_draft`
to false for a validation-only run. Both modes require the renderer checks
and installed Windows package checks. With draft creation enabled, the
workflow attaches all five installers to a draft prerelease.

Build all Linux package formats with:

```bash
APPIMAGE_EXTRACT_AND_RUN=1 npm run build:linux
```

Use `npm run build:deb`, `npm run build:rpm`, or
`APPIMAGE_EXTRACT_AND_RUN=1 npm run build:appimage` for an individual format.
Packages are written under `src-tauri/target/release/bundle/`.

## Project layout

| Path | Purpose |
| --- | --- |
| `frontend/` | Web renderer, styles, icons, and Tauri bridge |
| `frontend/renderer/tauri-app.js` | Application and renderer workflows |
| `src-tauri/src/main.rs` | Tauri commands, native windows, and application setup |
| `src-tauri/src/common/` | Cross-platform filesystem and application services |
| `src-tauri/src/workers/` | Linux copy, delete, transfer, and archive workers |
| `tests/` | Playwright renderer tests |
| `docs/CONVERSION_PLAN.md` | Feature status and platform verification matrix |
| `SPEC.md` | Product and interaction decisions |

## Documentation

- [CONVERSION_PLAN.md](docs/CONVERSION_PLAN.md) - implementation status and verification limits
- [CONVERSION_REMAINING.md](docs/CONVERSION_REMAINING.md) - deferred work and focused checks
- [SPEC.md](SPEC.md) - product and UX conventions
